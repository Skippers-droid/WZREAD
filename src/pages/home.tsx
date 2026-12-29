import { useEffect, useRef, useState } from 'react';
import { Navigate } from 'react-router-dom';
import {
  Avatar,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  TextField,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { isTauriRuntime } from '~/api/runtime';
import { activateAccount, getStoredAccount } from '~/api/account';

export interface AccountInfo {
  id: number;
  name: string;
  avatar: string;
}

export function dicebearUrl(seedSource: string): string {
  const seed = encodeURIComponent((seedSource || 'profile').trim() || 'profile');
  return `https://api.dicebear.com/9.x/avataaars/svg?seed=${seed}`;
}

function resolveAvatar(avatar: string, dataDir: string | null): string {
  if (!avatar) return dicebearUrl('profile');
  if (avatar.startsWith('data:') || avatar.startsWith('http')) return avatar;
  if (avatar.startsWith('profile.') || avatar.startsWith('profile-')) {
    return dataDir ? convertFileSrc(`${dataDir}/${avatar}`) : dicebearUrl('profile');
  }
  return dicebearUrl(avatar);
}

const HEADING_WORDS = ['reading', 'watching'];

function ReadingHeading() {
  const [wordIndex, setWordIndex] = useState(0);
  const [whoVisible, setWhoVisible] = useState(false);
  const [wordVisible, setWordVisible] = useState(false);

  useEffect(() => {
    const timers: number[] = [];
    timers.push(window.setTimeout(() => setWhoVisible(true), 60));
    timers.push(window.setTimeout(() => setWordVisible(true), 700));
    const interval = window.setInterval(() => {
      setWordVisible(false);
      timers.push(
        window.setTimeout(() => {
          setWordIndex((index) => (index + 1) % HEADING_WORDS.length);
          setWordVisible(true);
        }, 420),
      );
    }, 3600);
    return () => {
      timers.forEach((timer) => window.clearTimeout(timer));
      window.clearInterval(interval);
    };
  }, []);

  return (
    <Typography
      variant="h4"
      sx={{
        fontWeight: 800,
        letterSpacing: 1,
        textAlign: 'center',
        display: 'flex',
        alignItems: 'baseline',
        justifyContent: 'center',
        gap: 1.2,
        flexWrap: 'wrap',
      }}
    >
      <Box
        component="span"
        sx={{
          opacity: whoVisible ? 1 : 0,
          transform: whoVisible ? 'none' : 'translateY(8px)',
          transition: 'opacity 600ms ease, transform 600ms ease',
        }}
      >
        Who&apos;s
      </Box>
      <Box
        component="span"
        sx={{
          display: 'inline-block',
          minWidth: '8ch',
          opacity: wordVisible ? 1 : 0,
          transform: wordVisible ? 'none' : 'translateY(10px)',
          transition: 'opacity 420ms ease, transform 420ms ease',
        }}
      >
        {HEADING_WORDS[wordIndex]}?
      </Box>
    </Typography>
  );
}

export function Home() {
  const stored = getStoredAccount();
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const [accounts, setAccounts] = useState<AccountInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [createOpen, setCreateOpen] = useState(false);
  const [unlockTarget, setUnlockTarget] = useState<AccountInfo | null>(null);
  const [name, setName] = useState('');
  const [password, setPassword] = useState('');
  const [busy, setBusy] = useState(false);
  const [dataDir, setDataDir] = useState<string | null>(null);
  const [avatarPath, setAvatarPath] = useState<string | null>(null);
  const [avatarDataUrl, setAvatarDataUrl] = useState<string | null>(null);

  useEffect(() => {
    if (stored) return;
    (async () => {
      try {
        const list = await invoke<AccountInfo[]>('accounts_list');
        setAccounts(Array.isArray(list) ? list : []);
      } catch (err) {
        setError((err as Error)?.message || 'Could not load profiles');
      } finally {
        setLoading(false);
      }
      try {
        const dir = await invoke<string>('get_storage_dir');
        if (typeof dir === 'string') setDataDir(dir);
      } catch {
        // storage dir optional for rendering remote avatars
      }
    })();
  }, [stored]);

  if (stored) {
    return <Navigate to="/library" replace />;
  }

  const resetCreateForm = () => {
    setName('');
    setPassword('');
    setAvatarPath(null);
    setAvatarDataUrl(null);
    setError(null);
  };

  const pickAvatarImage = async () => {
    if (isTauriRuntime()) {
      try {
        const selected = await open({
          multiple: false,
          directory: false,
          filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif'] }],
        });
        if (typeof selected === 'string') {
          setAvatarPath(selected);
          setAvatarDataUrl(null);
        }
      } catch (err) {
        setError((err as Error)?.message || 'Could not open the file manager');
      }
      return;
    }
    fileInputRef.current?.click();
  };

  const handleBrowserFile = (file: File | undefined) => {
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === 'string') {
        setAvatarDataUrl(reader.result);
        setAvatarPath(null);
      }
    };
    reader.readAsDataURL(file);
  };

  const createPreview = avatarDataUrl
    ?? (avatarPath ? convertFileSrc(avatarPath) : dicebearUrl(name || 'profile'));

  const handleCreate = async () => {
    if (!name.trim() || password.length < 4) {
      setError('Enter a name and a password of at least 4 characters');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await invoke<AccountInfo & { session: string }>('accounts_create', {
        name: name.trim(),
        password,
        avatar: avatarDataUrl ?? name.trim(),
      });
      let avatar = result.avatar;
      if (avatarPath) {
        const updated = await invoke<{ avatar: string }>('accounts_set_avatar', {
          id: result.id,
          source_path: avatarPath,
        });
        avatar = updated.avatar;
      }
      setCreateOpen(false);
      await activateAccount({
        id: result.id,
        name: result.name,
        avatar,
        session: result.session,
      });
    } catch (err) {
      setError((err as Error)?.message || 'Could not create profile');
      setBusy(false);
    }
  };

  const handleUnlock = async () => {
    if (!unlockTarget) return;
    setBusy(true);
    setError(null);
    try {
      const result = await invoke<AccountInfo & { session: string }>('accounts_unlock', {
        id: unlockTarget.id,
        password,
      });
      setUnlockTarget(null);
      setPassword('');
      await activateAccount({
        id: result.id,
        name: result.name,
        avatar: result.avatar,
        session: result.session,
      });
    } catch (err) {
      setError((err as Error)?.message || 'Wrong password');
      setBusy(false);
    }
  };

  return (
    <Box
      data-ui="page.home"
      sx={{
        minHeight: '100vh',
        bgcolor: '#050505',
        color: '#fff',
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        justifyContent: 'center',
        p: { xs: 2, sm: 4 },
        gap: 4,
      }}
    >
      <ReadingHeading />

      {loading ? (
        <Typography variant="body2" sx={{ color: 'rgba(255,255,255,0.6)' }}>
          Loading profiles...
        </Typography>
      ) : (
        <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: { xs: 2, sm: 4 }, justifyContent: 'center' }}>
          {accounts.map((account) => (
            <Box
              key={account.id}
              component="button"
              onClick={() => {
                setPassword('');
                setError(null);
                setUnlockTarget(account);
              }}
              sx={{
                background: 'none',
                border: 'none',
                borderRadius: 2,
                p: 1,
                cursor: 'pointer',
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: 1,
                color: '#fff',
                '& .profile-avatar': {
                  transition: 'box-shadow 180ms ease',
                  boxShadow: '0 0 0 0 rgba(255,255,255,0)',
                },
                '&:hover .profile-avatar': {
                  boxShadow: '0 0 0 3px rgba(255,255,255,0.85)',
                },
              }}
            >
              <Avatar
                className="profile-avatar"
                src={resolveAvatar(account.avatar || account.name, dataDir)}
                sx={{ width: 96, height: 96, bgcolor: '#2a2a2a' }}
              />
              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                {account.name}
              </Typography>
            </Box>
          ))}
          <Box
            component="button"
            onClick={() => {
              resetCreateForm();
              setCreateOpen(true);
            }}
            sx={{
              background: 'none',
              border: 'none',
              borderRadius: 2,
              p: 1,
              cursor: 'pointer',
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              gap: 1,
              color: 'rgba(255,255,255,0.7)',
              '& .profile-avatar': {
                transition: 'box-shadow 180ms ease',
                boxShadow: '0 0 0 0 rgba(255,255,255,0)',
              },
              '&:hover .profile-avatar': {
                boxShadow: '0 0 0 3px rgba(255,255,255,0.85)',
              },
            }}
          >
            <Avatar
              className="profile-avatar"
              sx={{ width: 96, height: 96, bgcolor: '#151515', color: 'inherit' }}
            >
              <AddIcon fontSize="large" />
            </Avatar>
            <Typography variant="body2">Add profile</Typography>
          </Box>
        </Box>
      )}

      {error && !createOpen && !unlockTarget && (
        <Typography variant="body2" color="error">
          {error}
        </Typography>
      )}

      <Dialog open={createOpen} onClose={() => setCreateOpen(false)} maxWidth="xs" fullWidth>
        <DialogTitle sx={{ textAlign: 'center', fontWeight: 700 }}>Create profile</DialogTitle>
        <DialogContent sx={{ display: 'flex', flexDirection: 'column', gap: 2, pt: 1 }}>
          <Box sx={{ display: 'flex', justifyContent: 'center' }}>
            <Box
              component="button"
              type="button"
              onClick={() => void pickAvatarImage()}
              title="Choose an image"
              sx={{
                p: 0,
                m: 0,
                border: 'none',
                background: 'none',
                borderRadius: '50%',
                cursor: 'pointer',
                lineHeight: 0,
                '& .avatar-upload': {
                  border: '2px solid transparent',
                  transition: 'border-color 150ms ease',
                },
                '&:hover .avatar-upload': {
                  borderColor: '#fff',
                },
              }}
            >
              <Avatar
                className="avatar-upload"
                src={createPreview}
                sx={{ width: 88, height: 88, bgcolor: '#2a2a2a' }}
              />
            </Box>
            <input
              ref={fileInputRef}
              type="file"
              accept="image/png,image/jpeg,image/webp,image/gif"
              hidden
              onChange={(event) => {
                handleBrowserFile(event.target.files?.[0]);
                event.target.value = '';
              }}
            />
          </Box>
          <TextField
            autoFocus
            label="Profile name"
            value={name}
            onChange={(event) => setName(event.target.value)}
            inputProps={{ maxLength: 40 }}
          />
          <TextField
            label="Password"
            type="password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') void handleCreate();
            }}
          />
          {createOpen && error && (
            <Typography variant="body2" color="error">
              {error}
            </Typography>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setCreateOpen(false)}>Cancel</Button>
          <Button variant="contained" disabled={busy} onClick={() => void handleCreate()}>
            Create
          </Button>
        </DialogActions>
      </Dialog>

      <Dialog open={!!unlockTarget} onClose={() => setUnlockTarget(null)} maxWidth="xs" fullWidth>
        <DialogTitle sx={{ textAlign: 'center', fontWeight: 700 }}>
          Welcome back, {unlockTarget?.name}
        </DialogTitle>
        <DialogContent sx={{ pt: 1 }}>
          <TextField
            autoFocus
            fullWidth
            label="Password"
            type="password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') void handleUnlock();
            }}
          />
          {error && (
            <Typography variant="body2" color="error" sx={{ mt: 1 }}>
              {error}
            </Typography>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setUnlockTarget(null)}>Cancel</Button>
          <Button variant="contained" disabled={busy} onClick={() => void handleUnlock()}>
            Continue
          </Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
}
import { useEffect, useRef, useState } from 'react';
import { Navigate } from 'react-router-dom';
import {
  Avatar,
  Box,
  CircularProgress,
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
import { activateAccount, getStoredAccount } from '~/api/account';
import { apiFetch, isTauriRuntime, rawTauriInvoke } from '~/api/runtime';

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

function dataUrlToBytes(dataUrl: string): Uint8Array {
  const comma = dataUrl.indexOf(',');
  const base64 = comma >= 0 ? dataUrl.slice(comma + 1) : dataUrl;
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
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
  const [stored, setStored] = useState(() => getStoredAccount());
  const [checkingSession, setCheckingSession] = useState(() => Boolean(getStoredAccount()));
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const avatarFileRef = useRef<File | null>(null);
  const [accounts, setAccounts] = useState<AccountInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [createOpen, setCreateOpen] = useState(false);
  const [unlockTarget, setUnlockTarget] = useState<AccountInfo | null>(null);
  const [name, setName] = useState('');
  const [password, setPassword] = useState('');
  const [busy, setBusy] = useState(false);
  const [dataDir, setDataDir] = useState<string | null>(null);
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

  useEffect(() => {
    if (!stored) return;
    let cancelled = false;
    (async () => {
      let valid = false;
      try {
        valid = await invoke<boolean>('accounts_session_valid', { session: stored.session });
      } catch {
        valid = false;
      }
      if (cancelled) return;
      if (!valid) {
        localStorage.removeItem('wzreadAccount');
        setStored(null);
      }
      setCheckingSession(false);
    })();
    return () => {
      cancelled = true;
    };
  }, [stored]);

  if (checkingSession) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', minHeight: '60vh' }}>
        <CircularProgress sx={{ color: '#ffffff' }} />
      </Box>
    );
  }

  if (stored) {
    return <Navigate to="/library" replace />;
  }

  const resetCreateForm = () => {
    setName('');
    setPassword('');
    setAvatarDataUrl(null);
    avatarFileRef.current = null;
    setError(null);
  };

  const pickAvatarImage = () => {
    fileInputRef.current?.click();
  };

  const handleFile = (file: File | undefined) => {
    if (!file) return;
    if (file.size > 5 * 1024 * 1024) {
      setError('Image is larger than 5 MB');
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === 'string') {
        avatarFileRef.current = file;
        setAvatarDataUrl(reader.result);
        setError(null);
      }
    };
    reader.readAsDataURL(file);
  };

  const createPreview = avatarDataUrl ?? dicebearUrl(name || 'profile');

  const handleCreate = async () => {
    if (!name.trim() || password.length < 10) {
      setError('Enter a name and a password of at least 10 characters');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await invoke<AccountInfo & { session: string }>('accounts_create', {
        name: name.trim(),
        password,
        avatar: name.trim(),
      });
      let avatar = result.avatar;
      if (avatarDataUrl) {
        try {
          let updated: { avatar: string };
          if (isTauriRuntime()) {
            updated = await rawTauriInvoke<{ avatar: string }>('accounts_set_avatar', {
              session: result.session,
              data_base64: avatarDataUrl,
            });
          } else {
            const body = avatarFileRef.current
              ? await avatarFileRef.current.arrayBuffer()
              : dataUrlToBytes(avatarDataUrl);
            const response = await apiFetch(
              '/api/upload/avatar',
              {
                method: 'POST',
                headers: { 'Content-Type': 'application/octet-stream' },
                body: new Blob([body]),
              },
              { session: result.session },
            );
            const data = await response.json().catch(() => ({}));
            if (!response.ok) {
              throw new Error(data?.error || 'Could not save the profile image');
            }
            updated = data as { avatar: string };
          }
          avatar = updated.avatar;
        } catch (err) {
          setError((err as Error)?.message || 'Could not save the profile image');
        }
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
        '@supports (min-height: 100dvh)': { minHeight: '100dvh' },
        bgcolor: '#050505',
        color: '#fff',
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        justifyContent: 'center',
        p: { xs: 2, sm: 4 },
        pb: { xs: 'calc(112px + env(safe-area-inset-bottom, 0px))', sm: 6 },
        gap: 4,
        boxSizing: 'border-box',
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
                handleFile(event.target.files?.[0]);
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
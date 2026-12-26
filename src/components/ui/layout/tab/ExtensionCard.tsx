import { Box, Avatar, Button, CircularProgress, IconButton, Paper, Typography, useTheme } from "@mui/material";
import ExtensionIcon from "@mui/icons-material/Extension";
import DownloadIcon from "@mui/icons-material/Download";
import DeleteIcon from "@mui/icons-material/Delete";
import RefreshIcon from "@mui/icons-material/Refresh";
import type { ManifestExtension } from "./types";

export interface ExtensionCardProps {
  extension: ManifestExtension;
  isActive: boolean;
  isInstalled: boolean;
  isDownloading: boolean;
  isBusy: boolean;
  updateAvailable: boolean;
  sourceName: string;
  onActivate: () => void;
  onDeactivate: () => void;
  onUninstall: () => void;
  onInstall: () => void;
  onUpdate: () => void;
}

export function ExtensionCard({
  extension,
  isActive,
  isInstalled,
  isDownloading,
  isBusy,
  updateAvailable,
  sourceName,
  onActivate,
  onDeactivate,
  onUninstall,
  onInstall,
  onUpdate,
}: ExtensionCardProps) {
  const theme = useTheme();

  return (
    <Paper
      sx={{
        p: 2,
        height: "100%",
        display: "flex",
        flexDirection: "column",
        gap: 1.5,
        borderRadius: 2,
        border: `1px solid ${theme.palette.divider}`,
        bgcolor: isActive ? `${theme.palette.primary.main}0a` : "transparent",
      }}
    >
      <Box sx={{ display: "flex", gap: 1, alignItems: "center" }}>
        {extension.cover ? (
          <Avatar
            src={extension.cover}
            alt={extension.name}
            imgProps={{ loading: "lazy", decoding: "async" }}
            sx={{ width: 32, height: 32, borderRadius: 1, flexShrink: 0 }}
            variant="rounded"
          />
        ) : (
          <ExtensionIcon
            sx={{ color: theme.palette.text.secondary, fontSize: 32, flexShrink: 0 }}
          />
        )}
        <Box sx={{ minWidth: 0, flex: 1 }}>
          <Box sx={{ display: "flex", alignItems: "center", gap: 1, flexWrap: "wrap" }}>
            <Typography variant="body1" sx={{ fontWeight: 500, color: theme.palette.text.primary }} noWrap>
              {extension.name}
            </Typography>
          </Box>
          {sourceName && (
            <Typography variant="caption" sx={{ color: theme.palette.text.secondary, fontSize: "0.7rem", mt: 0.25 }}>
              {sourceName}
            </Typography>
          )}
        </Box>
      </Box>

      <Box sx={{ minWidth: 0, flex: 1 }}>
        <Typography variant="caption" sx={{ color: theme.palette.text.disabled }}>
          v{extension.version}
        </Typography>
        {extension.author && (
          <Typography variant="caption" sx={{ color: theme.palette.text.disabled }}>
            by {extension.author}
          </Typography>
        )}
        {extension.description && (
          <Typography variant="caption" sx={{ color: theme.palette.text.disabled, display: "block", mt: 0.5, lineHeight: 1.4 }}>
            {extension.description}
          </Typography>
        )}
      </Box>

      <Box sx={{ display: "flex", gap: 1, alignItems: "center", flexWrap: "wrap" }}>
        {isDownloading ? (
          <Button size="small" variant="contained" disabled sx={{ minWidth: 80 }}>
            <CircularProgress size={20} sx={{ color: theme.palette.primary.contrastText }} />
          </Button>
        ) : isActive ? (
          <>
            {updateAvailable && (
              <Button size="small" variant="contained" startIcon={<RefreshIcon />} onClick={onUpdate} disabled={isBusy}>
                Update
              </Button>
            )}
            <Button size="small" variant="outlined" color="error" onClick={onDeactivate} disabled={isBusy}>
              Deactivate
            </Button>
            <IconButton size="small" color="error" onClick={onUninstall} disabled={isBusy}>
              <DeleteIcon fontSize="small" />
            </IconButton>
          </>
        ) : isInstalled ? (
          <>
            {updateAvailable && (
              <Button size="small" variant="contained" startIcon={<RefreshIcon />} onClick={onUpdate} disabled={isBusy}>
                Update
              </Button>
            )}
            {!updateAvailable && (
              <Button size="small" variant="contained" onClick={onActivate} disabled={isBusy}>
                Installed
              </Button>
            )}
            <IconButton size="small" color="error" onClick={onUninstall} disabled={isBusy}>
              <DeleteIcon fontSize="small" />
            </IconButton>
          </>
        ) : (
          <Button size="small" variant="contained" startIcon={<DownloadIcon />} onClick={onInstall} disabled={isBusy}>
            Install
          </Button>
        )}
      </Box>
    </Paper>
  );
}
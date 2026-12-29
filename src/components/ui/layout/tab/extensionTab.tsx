import { useState, useEffect, useMemo } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useLocation } from "react-router-dom";
import {
  fetchSources,
  fetchSourceExtensions,
  setActiveExtension,
  uninstallExtension,
  useExtensionDownload,
} from "~/components";
import { fetchAllSettings } from "~/components/service/hooks/settings/useSettings";
import {
  Typography,
  Box,
  Button,
  Snackbar,
  Alert,
  useTheme,
  Tabs,
  Tab,
  Chip,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogContentText,
  DialogActions,
  TextField,
  CircularProgress,
  Avatar,
  IconButton,
  Tooltip,
} from "@mui/material";
import SearchIcon from "@mui/icons-material/Search";
import DeleteIcon from "@mui/icons-material/Delete";
import ExtensionIcon from "@mui/icons-material/Extension";

import type { ManifestExtension } from "./types";

export function ExtensionsTab() {
  const theme = useTheme();
  const queryClient = useQueryClient();
  const location = useLocation();
  const [snackbar, setSnackbar] = useState<{
    open: boolean;
    message: string;
    severity: "success" | "error";
  }>({
    open: false,
    message: "",
    severity: "success",
  });
  const [activating, setActivating] = useState<string | null>(null);
  const [uninstallDialog, setUninstallDialog] = useState<{
    open: boolean;
    extensionId: string;
    extensionName: string;
  }>({
    open: false,
    extensionId: "",
    extensionName: "",
  });
  const { downloadExtension, isDownloading, error, completed, reset } =
    useExtensionDownload();
  const [downloadingExtId, setDownloadingExtId] = useState<string | null>(null);
  const [kindTab, setKindTab] = useState<"comic" | "novel" | "anime">("comic");
  const [page, setPage] = useState(1);
  const [showNsfw, setShowNsfw] = useState(false);
  const pageSize = 24;

  const { data: _, isLoading: sourcesLoading } = useQuery({
    queryKey: ["sources"],
    queryFn: () => fetchSources(),
  });

  const { data: settingsData, isLoading: settingsLoading } = useQuery({
    queryKey: ["allSettings"],
    queryFn: () => fetchAllSettings(),
  });

  const {
    data: extData,
    isLoading: extensionsLoading,
  } = useQuery({
    queryKey: ["extensions", kindTab, showNsfw],
    queryFn: () => fetchSourceExtensions(1, pageSize, undefined, kindTab, showNsfw),
    staleTime: 60 * 1000,
  });

  const isLoading = sourcesLoading || extensionsLoading || settingsLoading;

  const normalizeExtId = (id: unknown) =>
    String(id ?? "").replace(/^tachiyomi:/, "").toLowerCase();

  const mergeInstallState = (list: ManifestExtension[]) => {
    const seen = new Set<string>();
    return list
      .filter((ext: any) => {
        const key = normalizeExtId(ext.id);
        if (seen.has(key)) return false;
        seen.add(key);
        return true;
      })
      .map((ext: any) => {
        const activeExt = settingsData?.active_extensions?.find(
          (a: any) => normalizeExtId(a.id) === normalizeExtId(ext.id),
        );
        return {
          ...ext,
          kind: String(ext.kind || "comic").toLowerCase(),
          isInstalled: activeExt
            ? activeExt.download_status === "completed" || activeExt.is_active
            : false,
          isActive: activeExt ? activeExt.is_active : false,
          source_name: ext.source_name || "",
          source_id: ext.source_id,
        };
      });
  };

  const extensionsWithInstallState = useMemo(
    () => mergeInstallState(extData?.extensions ?? []),
    [extData, settingsData],
  );

  const [searchQuery, setSearchQuery] = useState("");
  const [searchPage, setSearchPage] = useState(1);
  const [searchActive, setSearchActive] = useState(false);

  const { data: searchData } = useQuery({
    queryKey: ["extensions", "search", searchQuery, kindTab, showNsfw, searchPage],
    queryFn: () =>
      fetchSourceExtensions(searchPage, pageSize, searchQuery, kindTab, showNsfw),
    enabled: searchActive && searchQuery.trim().length > 0,
  });

  const catalog = useMemo(() => {
    if (searchActive && searchQuery.trim()) {
      return mergeInstallState(searchData?.extensions ?? []);
    }
    return extensionsWithInstallState;
  }, [searchActive, searchQuery, searchData, extensionsWithInstallState, settingsData]);

  const visibleExtensions = useMemo(
    () =>
      catalog.filter((ext: any) => {
        const k =
          ext.kind === "novel" || ext.kind === "anime" ? ext.kind : "comic";
        return k === kindTab;
      }),
    [catalog, kindTab],
  );

  useEffect(() => {
    setSearchPage(1);
    setPage(1);
  }, [kindTab, showNsfw]);

  const categories = useMemo(() => {
    const counts: Record<string, number> = { comic: 0, novel: 0, anime: 0 };
    for (const ext of extensionsWithInstallState)
      counts[ext.kind] = (counts[ext.kind] || 0) + 1;
    return [
      { value: "comic", label: "Comic", count: counts.comic },
      { value: "novel", label: "Novel", count: counts.novel },
      { value: "anime", label: "Anime", count: counts.anime },
    ];
  }, [extensionsWithInstallState]);

  useEffect(() => {
    if (completed && downloadingExtId) {
      const extName =
        extensionsWithInstallState.find((e) => e.id === downloadingExtId)?.name ||
        'Extension';
      setSnackbar({
        open: true,
        message: `"${extName}" has been downloaded`,
        severity: 'success',
      });
      setDownloadingExtId(null);
      reset();
      queryClient.invalidateQueries({ queryKey: ["allSettings"] });
    }
  }, [
    completed,
    downloadingExtId,
    queryClient,
    reset,
    extensionsWithInstallState,
  ]);


  useEffect(() => {
    queryClient.invalidateQueries({ queryKey: ["sources"] });
    queryClient.invalidateQueries({ queryKey: ["extensions"] });
    queryClient.invalidateQueries({ queryKey: ["allSettings"] });
  }, [location.pathname, queryClient]);

  useEffect(() => {
    if (error && downloadingExtId) {
      setSnackbar({
        open: true,
        message: error,
        severity: "error",
      });
      setDownloadingExtId(null);
      reset();
    }
  }, [error, downloadingExtId, reset]);

  const handleActivateExtension = async (id: string, name: string) => {
    if (activating) return;

    setActivating(id);
    try {
      await setActiveExtension(id, true);
      setSnackbar({
        open: true,
        message: `"${name}" has been activated`,
        severity: "success",
      });
      queryClient.invalidateQueries({ queryKey: ["sources"] });
      queryClient.invalidateQueries({ queryKey: ["extensions"] });
      queryClient.invalidateQueries({ queryKey: ["allSettings"] });
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || "Failed to activate extension",
        severity: "error",
      });
    } finally {
      setActivating(null);
    }
  };

  const handleDeactivateExtension = async (id: string, name: string) => {
    if (activating) return;

    setActivating(id);
    try {
      await setActiveExtension(id, false);
      setSnackbar({
        open: true,
        message: `"${name}" has been deactivated`,
        severity: "success",
      });
      queryClient.invalidateQueries({ queryKey: ["sources"] });
      queryClient.invalidateQueries({ queryKey: ["extensions"] });
      queryClient.invalidateQueries({ queryKey: ["allSettings"] });
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || "Failed to deactivate extension",
        severity: "error",
      });
    } finally {
      setActivating(null);
    }
  };

  const handleUninstallExtension = async (id: string, name: string) => {
    setUninstallDialog({ open: false, extensionId: "", extensionName: "" });
    try {
      await uninstallExtension(id);
      setSnackbar({
        open: true,
        message: `"${name}" has been uninstalled`,
        severity: "success",
      });

      queryClient.invalidateQueries({ queryKey: ["allSettings"] });
      queryClient.invalidateQueries({ queryKey: ["sources"] });
      queryClient.invalidateQueries({ queryKey: ["extensions"] });
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || "Failed to uninstall extension",
        severity: "error",
      });
    }
  };

  const handleDownloadExtension = async (id: string, _name: string, sourceId?: string | number, sourceName?: string) => {
    if (isDownloading) return;

    setDownloadingExtId(id);
    reset();
    try {
      await downloadExtension(id, sourceId, sourceName);
    } catch (err) {
      console.error("Download error:", err);
      setSnackbar({
        open: true,
        message: (err as Error).message || "Failed to start download",
        severity: "error",
      });
      setDownloadingExtId(null);
      reset();
    }
  };

  const closeSnackbar = () => {
    setSnackbar({ ...snackbar, open: false });
  };

  const closeUninstallDialog = () => {
    setUninstallDialog({ open: false, extensionId: "", extensionName: "" });
  };

  if (isLoading) {
    return (
      <Box sx={{ display: "flex", justifyContent: "center", py: 6 }}>
        <CircularProgress sx={{ color: '#ffffff' }} />
      </Box>
    );
  }

  const isDownloadingThis = (extId: string) =>
      downloadingExtId === extId && isDownloading;

    return (
    <>
      <Box sx={{ px: { xs: 1, sm: 2 }, mb: 1, textAlign: "center" }}>
        <Tabs
          value={kindTab}
          onChange={(_e, value) => setKindTab(value)}
          centered
          sx={{
            minWidth: 320,
            justifyContent: "center",
            alignItems: "center",
          }}
          variant="standard"
        >
          {categories.map((c) => (
            <Tab
              key={c.value}
              value={c.value}
              label={c.label}
            />
          ))}
        </Tabs>
        <TextField
          size="small"
          placeholder="Search extensions"
          value={searchQuery}
          onChange={(e) => {
            setSearchQuery(e.target.value);
            if (!e.target.value.trim()) {
              setSearchActive(false);
              setSearchPage(1);
              setPage(1);
            }
          }}
          onKeyPress={(e) => {
            if (e.key === "Enter") {
              setSearchActive(true);
              setSearchPage(1);
              setPage(1);
            }
          }}
          sx={{
            mt: 1,
            maxWidth: 420,
            mx: "auto",
            display: "block",
          }}
          InputProps={{
            endAdornment: (
              <SearchIcon
                fontSize="small"
                sx={{ ml: 1, color: theme.palette.text.secondary }}
              />
            ),
          }}
        />
        <Box sx={{ display: "flex", justifyContent: "center", mt: 1 }}>
          <Chip
            label="NSFW"
            size="small"
            clickable
            onClick={() => setShowNsfw((v) => !v)}
            sx={{
              bgcolor: showNsfw
                    ? `${theme.palette.primary.main}33`
                    : "transparent",
              color: showNsfw
                ? theme.palette.primary.main
                : theme.palette.text.secondary,
              border: `1px solid ${
                showNsfw
                  ? `${theme.palette.primary.main}66`
                  : theme.palette.divider
              }`,
            }}
          />
        </Box>
      </Box>
      <Box sx={{ px: { xs: 1, sm: 2 } }}>
        {visibleExtensions.length === 0 ? (
          <Box sx={{ p: { xs: 2, sm: 4 }, textAlign: "center" }}>
            <Typography
              variant="body1"
              sx={{ color: theme.palette.text.secondary }}
            >
              {searchQuery.trim()
                ? `No extensions match "${searchQuery.trim()}"`
                : kindTab === "anime"
                  ? "No anime extensions available"
                  : kindTab === "novel"
                    ? "No novel extensions available"
                    : "No comic extensions available"}
            </Typography>
          </Box>
        ) : (
                  <>
  <Box sx={{ border: `1px solid ${theme.palette.divider}`, borderRadius: 2, overflow: "hidden" }}>
    <Box sx={{ display: { xs: "none", md: "flex" }, alignItems: "center", gap: 1.5, px: 2, py: 1, borderBottom: `1px solid ${theme.palette.divider}` }}>
      <Typography variant="caption" sx={{ flex: 1.6, fontWeight: 600, color: theme.palette.text.secondary }}>Extension</Typography>
      <Typography variant="caption" sx={{ width: 96, fontWeight: 600, color: theme.palette.text.secondary }}>Kind</Typography>
      <Typography variant="caption" sx={{ width: 124, fontWeight: 600, color: theme.palette.text.secondary }}>Status</Typography>
      <Typography variant="caption" sx={{ width: 230, fontWeight: 600, color: theme.palette.text.secondary }}>Actions</Typography>
    </Box>
    {visibleExtensions.slice(0, page * pageSize).map((ext: any) => {
      const downloading = isDownloadingThis(ext.id);
      const label = downloading
        ? "Downloading"
        : ext.isActive
          ? "Active"
          : ext.isInstalled
            ? "Installed"
            : "Not installed";
      const color = ext.isActive
        ? theme.palette.success.main
        : ext.isInstalled
          ? theme.palette.warning.main
          : theme.palette.text.disabled;
      return (
        <Box
          key={ext.id}
          sx={{
            display: "flex",
            flexWrap: { xs: "wrap", md: "nowrap" },
            alignItems: "center",
            gap: 1.5,
            px: 2,
            py: 1.5,
            borderBottom: `1px solid ${theme.palette.divider}`,
            "&:last-of-type": { borderBottom: "none" },
            "&:hover": { bgcolor: `${theme.palette.primary.main}0f` },
          }}
        >
          <Box sx={{ display: "flex", alignItems: "center", gap: 1.5, minWidth: 0, flex: { md: 1.6 }, width: { xs: "100%", md: "auto" } }}>
            <Avatar
              src={ext.cover || ext.icon_url || undefined}
              variant="rounded"
              sx={{ width: 40, height: 40, bgcolor: `${theme.palette.primary.main}22`, color: theme.palette.primary.main }}
            >
              <ExtensionIcon fontSize="small" />
            </Avatar>
            <Box sx={{ minWidth: 0 }}>
              <Typography variant="body2" noWrap sx={{ fontWeight: 600, color: theme.palette.text.primary }}>
                {ext.name}
              </Typography>
              <Typography variant="caption" noWrap sx={{ display: "block", color: theme.palette.text.secondary }}>
                {ext.source_name || ext.description || ext.version || ""}
              </Typography>
            </Box>
          </Box>
          <Typography variant="body2" sx={{ width: { md: 96 }, color: theme.palette.text.secondary, textTransform: "capitalize" }}>
            {String(ext.kind || "comic")}
          </Typography>
          <Box sx={{ width: { md: 124 } }}>
            <Chip label={label} size="small" sx={{ fontSize: "0.7rem", height: 22, bgcolor: `${color}22`, color }} />
          </Box>
          <Box sx={{ display: "flex", gap: 1, alignItems: "center", width: { md: 230 } }}>
            {downloading ? (
              <CircularProgress size={20} sx={{ color: theme.palette.primary.main }} />
            ) : (
              <>
                {!ext.isInstalled ? (
                  <Button
                    size="small"
                    variant="outlined"
                    onClick={() => handleDownloadExtension(ext.id, ext.name, ext.source_id, ext.source_name)}
                  >
                    Install
                  </Button>
                ) : ext.isActive ? (
                  <Button
                    size="small"
                    variant="outlined"
                    disabled={!!activating}
                    onClick={() => handleDeactivateExtension(ext.id, ext.name)}
                  >
                    Deactivate
                  </Button>
                ) : (
                  <Button
                    size="small"
                    variant="outlined"
                    disabled={!!activating}
                    onClick={() => handleActivateExtension(ext.id, ext.name)}
                  >
                    Activate
                  </Button>
                )}
                {ext.isInstalled && (
                  <Tooltip title="Uninstall">
                    <IconButton
                      size="small"
                      sx={{ color: theme.palette.error.main }}
                      onClick={() =>
                        setUninstallDialog({ open: true, extensionId: ext.id, extensionName: ext.name })
                      }
                    >
                      <DeleteIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                )}
              </>
            )}
          </Box>
        </Box>
      );
    })}
  </Box>
  {!searchQuery.trim() && (
    <Box sx={{ display: "flex", justifyContent: "center", py: 2 }}>
      <Button variant="outlined" onClick={() => setPage((p) => p + 1)}>
        Load more
      </Button>
    </Box>
  )}
</>
                            )}
                  </Box>
      <Snackbar
        open={snackbar.open}
        autoHideDuration={6000}
        onClose={closeSnackbar}
        anchorOrigin={{ vertical: "bottom", horizontal: "center" }}
      >
        <Alert
          onClose={closeSnackbar}
          severity={snackbar.severity}
          sx={{
            bgcolor: theme.palette.background.paper,
            color: theme.palette.text.primary,
            borderRadius: 2,
            "& .MuiAlert-icon": {
              color:
                snackbar.severity === "success"
                  ? theme.palette.success.main
                  : theme.palette.error.main,
            },
          }}
        >
          {snackbar.message}
        </Alert>
      </Snackbar>

      <Dialog open={uninstallDialog.open} onClose={closeUninstallDialog}>
        <DialogTitle>Uninstall Extension</DialogTitle>
        <DialogContent>
          <DialogContentText>
            Are you sure you want to uninstall "{uninstallDialog.extensionName}
            "? This will remove the extension and deactivate it.
          </DialogContentText>
        </DialogContent>
        <DialogActions>
          <Button onClick={closeUninstallDialog}>Cancel</Button>
          <Button
            onClick={() =>
              handleUninstallExtension(
                uninstallDialog.extensionId,
                uninstallDialog.extensionName,
              )
            }
            color="error"
            variant="contained"
          >
            Uninstall
          </Button>
        </DialogActions>
      </Dialog>
    </>
  );
}

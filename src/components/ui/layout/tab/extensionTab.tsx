import { useState, useEffect, useMemo, useRef } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useLocation, useNavigate } from "react-router-dom";
import {
  fetchSources,
  fetchSourceExtensions,
  setActiveExtension,
  uninstallExtension,
  useExtensionDownload,
} from "~/components";
import { fetchAllSettings, invalidateAllSettingsCache } from "~/components/service/hooks/settings/useSettings";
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
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const location = useLocation();
  const [snackbar, setSnackbar] = useState<{
    open: boolean;
    message: string;
    severity: "success" | "error";
  }>({ open: false, message: "", severity: "success" });
  const [activating, setActivating] = useState<string | null>(null);
  const [uninstallDialog, setUninstallDialog] = useState<{
    open: boolean;
    extensionId: string;
    extensionName: string;
  }>({ open: false, extensionId: "", extensionName: "" });
  const { downloadExtension, isDownloading, error, completed, reset } =
    useExtensionDownload();
  const [downloadingExtId, setDownloadingExtId] = useState<string | null>(null);
  const [kindTab, setKindTab] = useState<"comic" | "novel" | "anime">("comic");
  const [page, setPage] = useState(1);
  const [showNsfw, setShowNsfw] = useState(false);
  const [accumulated, setAccumulated] = useState<any[]>([]);
  const [totalCount, setTotalCount] = useState(0);
  const pageSize = 24;

  useQuery({
    queryKey: ["sources"],
    queryFn: () => fetchSources(),
  });

  const { data: settingsData } = useQuery({
    queryKey: ["allSettings"],
    queryFn: () => fetchAllSettings(),
  });

  const { data: extData, isLoading: extensionsLoading, isFetching: extensionsFetching, error: extensionsError, refetch: refetchExtensions } = useQuery({
    queryKey: ["extensions", kindTab, showNsfw, page],
    queryFn: () => fetchSourceExtensions(page, pageSize, undefined, kindTab, showNsfw),
    staleTime: 60 * 1000,
  });


  const normalizeExtId = (id: unknown) =>
    String(id ?? "").replace(/^(tachiyomi|lnreader|aidoku|paperback|compat):/, "").toLowerCase();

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
        const installed = ext.is_loaded === true || ext.download_status === "completed";
        const hasActiveExtensionState = Array.isArray(settingsData?.active_extensions);
        const isActive = hasActiveExtensionState
          ? activeExt?.is_active === true
          : ext.is_active === true;
        return {
          ...ext,
          kind: String(ext.kind || "comic").toLowerCase(),
          isInstalled: installed || Boolean(activeExt),
          isActive,
          source_name: ext.source_name || "",
          source_id: ext.source_id,
        };
      });
  };

  useEffect(() => {
    if (!extData) return;
    const incoming = extData.extensions ?? [];
    setTotalCount(extData.total ?? incoming.length);
    setAccumulated((prev) => {
      if (page === 1) return incoming;
      const map = new Map<string, any>();
      for (const item of prev) map.set(normalizeExtId(item.id), item);
      for (const item of incoming) map.set(normalizeExtId(item.id), item);
      return [...map.values()];
    });
  }, [extData, page]);

  useEffect(() => {
    setPage(1);
  }, [kindTab, showNsfw]);

  const extensionsWithInstallState = useMemo(
    () => mergeInstallState(accumulated),
    [accumulated, settingsData],
  );

  const [searchQuery, setSearchQuery] = useState("");
  const [searchPage, setSearchPage] = useState(1);
  const [searchActive, setSearchActive] = useState(false);

  const { data: searchData } = useQuery({
    queryKey: ["extensions", "search", searchQuery, kindTab, showNsfw, searchPage],
    queryFn: () => fetchSourceExtensions(searchPage, pageSize, searchQuery, kindTab, showNsfw),
    enabled: searchActive && searchQuery.trim().length > 0,
  });

  const searchCatalog = useMemo(
    () => mergeInstallState(searchData?.extensions ?? []),
    [searchData, settingsData],
  );

  const visibleExtensions = useMemo(() => {
    const source = searchActive && searchQuery.trim() ? searchCatalog : extensionsWithInstallState;
    return source.filter((ext: any) => {
      const k = ext.kind === "novel" || ext.kind === "anime" ? ext.kind : "comic";
      return k === kindTab;
    });
  }, [searchActive, searchQuery, searchCatalog, extensionsWithInstallState, kindTab]);

  const categories = useMemo(() => {
    const counts: Record<string, number> = { comic: 0, novel: 0, anime: 0 };
    for (const ext of extensionsWithInstallState) {
      counts[ext.kind] = (counts[ext.kind] || 0) + 1;
    }
    return [
      { value: "comic", label: "Comic", count: counts.comic },
      { value: "novel", label: "Novel", count: counts.novel },
      { value: "anime", label: "Anime", count: counts.anime },
    ];
  }, [extensionsWithInstallState]);

  const completedRef = useRef<string | null>(null);

  useEffect(() => {
    if (completed && downloadingExtId && completedRef.current !== downloadingExtId) {
      completedRef.current = downloadingExtId;
      const extName =
        extensionsWithInstallState.find((e) => e.id === downloadingExtId)?.name || "Extension";
      setSnackbar({
        open: true,
        message: `"${extName}" has been downloaded`,
        severity: "success",
      });
      setDownloadingExtId(null);
      reset();
      invalidateAllSettingsCache();
      queryClient.invalidateQueries({ queryKey: ["allSettings"] });
      queryClient.invalidateQueries({ queryKey: ["extensions"] });
      queryClient.invalidateQueries({ queryKey: ["sources"] });
    }
  }, [completed, downloadingExtId, queryClient, reset, extensionsWithInstallState]);

  useEffect(() => {
    invalidateAllSettingsCache();
    queryClient.invalidateQueries({ queryKey: ["sources"] });
    queryClient.invalidateQueries({ queryKey: ["extensions"] });
    queryClient.invalidateQueries({ queryKey: ["allSettings"] });
  }, [location.pathname, queryClient]);

  useEffect(() => {
    if (error && downloadingExtId) {
      setSnackbar({ open: true, message: error, severity: "error" });
      setDownloadingExtId(null);
      reset();
    }
  }, [error, downloadingExtId, reset]);

  const handleActivateExtension = async (id: string, name: string) => {
    if (activating) return;
    setActivating(id);
    try {
      await setActiveExtension(id, true);
      invalidateAllSettingsCache();
      setSnackbar({ open: true, message: `"${name}" has been activated`, severity: "success" });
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
      invalidateAllSettingsCache();
      setSnackbar({ open: true, message: `"${name}" has been deactivated`, severity: "success" });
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
      invalidateAllSettingsCache();
      setSnackbar({ open: true, message: `"${name}" has been uninstalled`, severity: "success" });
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

  const handleDownloadExtension = async (
    id: string,
    _name: string,
    sourceId?: string | number,
    sourceName?: string,
  ) => {
    if (isDownloading) return;
    completedRef.current = null;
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

  if ((extensionsLoading || extensionsFetching) && accumulated.length === 0) {
    return (
      <Box sx={{ display: "flex", justifyContent: "center", py: 6 }}>
        <CircularProgress sx={{ color: theme.palette.primary.main }} />
      </Box>
    );
  }

  const isDownloadingThis = (extId: string) => downloadingExtId === extId && isDownloading;
  const hasMore = !(searchActive && searchQuery.trim())
    ? accumulated.length < totalCount
    : (searchData?.extensions?.length ?? 0) + (searchPage - 1) * pageSize < (searchData?.total ?? 0);

  return (
    <>
      <Box sx={{ px: { xs: 1, sm: 2 }, mb: 1, textAlign: "center" }}>
        <Tabs
          value={kindTab}
          onChange={(_e, value) => setKindTab(value)}
          centered
          variant="standard"
        >
          {categories.map((c) => (
            <Tab key={c.value} value={c.value} label={c.label} />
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
          sx={{ mt: 1, maxWidth: 420, mx: "auto", display: "block" }}
          InputProps={{
            endAdornment: (
              <SearchIcon fontSize="small" sx={{ ml: 1, color: theme.palette.text.secondary }} />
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
              bgcolor: showNsfw ? `${theme.palette.primary.main}33` : "transparent",
              color: showNsfw ? theme.palette.primary.main : theme.palette.text.secondary,
              border: `1px solid ${showNsfw ? `${theme.palette.primary.main}66` : theme.palette.divider}`,
            }}
          />
        </Box>
      </Box>

      <Box sx={{ px: { xs: 1, sm: 2 }, pb: 3 }}>
        {visibleExtensions.length === 0 ? (
          <Box sx={{ p: { xs: 2, sm: 4 }, textAlign: "center" }}>
            {extensionsError ? (
              <>
                <Alert severity="error" sx={{ mb: 2, textAlign: "left" }}>
                  Failed to load extensions: {(extensionsError as Error).message}
                </Alert>
                <Button variant="outlined" onClick={() => void refetchExtensions()}>Retry</Button>
              </>
            ) : (
            <Typography variant="body1" sx={{ color: theme.palette.text.secondary }}>
              {searchQuery.trim()
                ? `No extensions match "${searchQuery.trim()}"`
                : kindTab === "anime"
                  ? "No anime extensions available"
                  : kindTab === "novel"
                    ? "No novel extensions available"
                    : "No comic extensions available"}
            </Typography>
            )}
          </Box>
        ) : (
          <Box
            sx={{
              border: `1px solid ${theme.palette.divider}`,
              borderRadius: 2,
              overflow: "hidden",
            }}
          >
            {visibleExtensions.map((ext: any) => {
              const downloading = isDownloadingThis(ext.id);
              const isExternal =
                String(ext.extension_type || "").toLowerCase() === "lnreader" ||
                String(ext.extension_type || "").toLowerCase() === "aidoku";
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
                    "&:hover": { bgcolor: `${theme.palette.primary.main}0f` },
                    cursor: ext.isInstalled ? "pointer" : "default",
                  }}
                  onClick={() => {
                    if (ext.isInstalled) navigate(`/extension/${encodeURIComponent(ext.id)}`);
                  }}
                >
                  <Box
                    sx={{
                      display: "flex",
                      alignItems: "center",
                      gap: 1.5,
                      minWidth: 0,
                      flex: { md: 1.6 },
                      width: { xs: "100%", md: "auto" },
                    }}
                  >
                    <Avatar
                      src={ext.cover || ext.icon_url || undefined}
                      variant="rounded"
                      sx={{
                        width: 40,
                        height: 40,
                        bgcolor: `${theme.palette.primary.main}22`,
                        color: theme.palette.primary.main,
                      }}
                    >
                      <ExtensionIcon fontSize="small" />
                    </Avatar>
                    <Box sx={{ minWidth: 0 }}>
                      <Box sx={{ display: "flex", alignItems: "baseline", gap: 1, minWidth: 0 }}>
                        <Typography
                          variant="body2"
                          noWrap
                          sx={{ fontWeight: 600, color: theme.palette.text.primary }}
                        >
                          {ext.name}
                        </Typography>
                        <Typography
                          variant="caption"
                          sx={{
                            color: theme.palette.text.secondary,
                            textTransform: "lowercase",
                            flexShrink: 0,
                            fontSize: "0.72rem",
                          }}
                        >
                          {String(ext.kind || "comic")}
                        </Typography>
                      </Box>
                      <Typography
                        variant="caption"
                        noWrap
                        sx={{ display: "block", color: theme.palette.text.secondary }}
                      >
                        {ext.source_name || ext.description || ext.version || ""}
                      </Typography>
                    </Box>
                  </Box>
                  <Box
                    sx={{ display: "flex", gap: 1, alignItems: "center", ml: { md: "auto" } }}
                    onClick={(e) => e.stopPropagation()}
                  >
                    {downloading ? (
                      <CircularProgress size={20} sx={{ color: theme.palette.primary.main }} />
                    ) : (
                      <>
                        {!ext.isInstalled ? (
                          <Button
                            size="small"
                            variant="outlined"
                            onClick={() =>
                              handleDownloadExtension(ext.id, ext.name, ext.source_id, ext.source_name)
                            }
                          >
                            Install
                          </Button>
                        ) : (
                          <>
                            {isExternal && (
                              <Button
                                size="small"
                                variant="outlined"
                                onClick={() => navigate(`/extension/${encodeURIComponent(ext.id)}`)}
                              >
                                Open
                              </Button>
                            )}
                            {ext.isActive ? (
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
                          </>
                        )}
                        {ext.isInstalled && (
                          <Tooltip title="Uninstall">
                            <IconButton
                              size="small"
                              sx={{ color: theme.palette.error.main }}
                              onClick={() =>
                                setUninstallDialog({
                                  open: true,
                                  extensionId: ext.id,
                                  extensionName: ext.name,
                                })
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
        )}
        {hasMore && (
          <Box sx={{ display: "flex", justifyContent: "center", py: 2 }}>
            <Button
              variant="outlined"
              disabled={extensionsLoading}
              onClick={() => {
                if (searchActive && searchQuery.trim()) setSearchPage((p) => p + 1);
                else setPage((p) => p + 1);
              }}
            >
              {extensionsLoading ? <CircularProgress size={18} /> : "Load more"}
            </Button>
          </Box>
        )}
      </Box>

      <Snackbar
        open={snackbar.open}
        autoHideDuration={6000}
        onClose={() => setSnackbar({ ...snackbar, open: false })}
        anchorOrigin={{ vertical: "bottom", horizontal: "center" }}
      >
        <Alert
          onClose={() => setSnackbar({ ...snackbar, open: false })}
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

      <Dialog
        open={uninstallDialog.open}
        onClose={closeUninstallDialog}
      >
        <DialogTitle>Uninstall Extension</DialogTitle>
        <DialogContent>
          <DialogContentText>
            Are you sure you want to uninstall "{uninstallDialog.extensionName}"?
          </DialogContentText>
        </DialogContent>
        <DialogActions>
          <Button onClick={closeUninstallDialog}>Cancel</Button>
          <Button
            color="error"
            onClick={() =>
              handleUninstallExtension(
                uninstallDialog.extensionId,
                uninstallDialog.extensionName,
              )
            }
          >
            Uninstall
          </Button>
        </DialogActions>
      </Dialog>
    </>
  );

  function closeUninstallDialog() {
    setUninstallDialog({ open: false, extensionId: "", extensionName: "" });
  }
}

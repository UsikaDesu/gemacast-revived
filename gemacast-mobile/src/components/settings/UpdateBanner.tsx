import { useState } from 'react';
import { useUpdateController } from '../../controllers';
import { Download, RefreshCw, AlertTriangle, RotateCcw, X } from 'lucide-react';

export function UpdateBannerView({
  state,
  checkForUpdates,
  startDownload,
  installUpdate,
  retry,
}: ReturnType<typeof useUpdateController>) {
  if (state.status === 'up-to-date' || state.status === 'idle') {
    return (
      <div className="surface-card mb-4 flex items-center justify-between gap-3 rounded-lg p-3.5">
        <span className="text-[0.85rem] text-muted-foreground">App is up to date</span>
        <button
          type="button"
          onClick={checkForUpdates}
          className="inline-flex min-h-10 items-center gap-2 rounded-default border border-border bg-background px-3.5 py-2 text-[0.8rem] font-medium text-foreground transition-colors hover:bg-accent active:bg-accent/80"
        >
          <RefreshCw className="h-3.5 w-3.5" />
          Check
        </button>
      </div>
    );
  }

  return (
    <div className="surface-card mb-4 rounded-lg p-3.5">
      {state.status === 'checking' && (
        <div className="flex items-center gap-3 text-muted-foreground">
          <RefreshCw className="h-4 w-4 animate-spin" />
          <span className="text-[0.85rem]">Checking for updates...</span>
        </div>
      )}

      {state.status === 'available' && (
        <div className="flex items-center justify-between gap-3">
          <div className="min-w-0 flex-1">
            <p className="text-[0.9rem] font-semibold text-foreground">Update Available</p>
            <p className="text-[0.8rem] text-muted-foreground">v{state.version}</p>
          </div>
          <button
            type="button"
            className="flex items-center gap-2 rounded-lg bg-primary px-4 py-2 text-[0.85rem] font-medium text-primary-foreground transition-colors hover:bg-primary/90 active:bg-primary/80"
            onClick={startDownload}
          >
            <Download className="h-4 w-4" />
            Download
          </button>
        </div>
      )}

      {state.status === 'downloading' && (
        <div className="space-y-2">
          <div className="flex items-center justify-between">
            <span className="text-[0.85rem] font-medium text-foreground">Downloading...</span>
            <span className="text-[0.8rem] tabular-nums text-muted-foreground">
              {state.percent}%
            </span>
          </div>
          <div className="h-2 overflow-hidden rounded-full bg-accent">
            <div
              className="h-full rounded-full bg-primary transition-all duration-300 ease-out"
              style={{ width: `${state.percent}%` }}
            />
          </div>
        </div>
      )}

      {state.status === 'ready' && (
        <div className="flex items-center justify-between gap-3">
          <div className="min-w-0 flex-1">
            <p className="text-[0.9rem] font-semibold text-foreground">Ready to Install</p>
            <p className="text-[0.8rem] text-muted-foreground">v{state.version}</p>
          </div>
          <button
            type="button"
            className="flex items-center gap-2 rounded-lg bg-primary px-4 py-2 text-[0.85rem] font-medium text-primary-foreground transition-colors hover:bg-primary/90 active:bg-primary/80"
            onClick={installUpdate}
          >
            <Download className="h-4 w-4" />
            Install
          </button>
        </div>
      )}

      {state.status === 'installing' && (
        <div className="flex items-center gap-3 text-muted-foreground">
          <RefreshCw className="h-4 w-4 animate-spin" />
          <span className="text-[0.85rem]">Opening installer...</span>
        </div>
      )}

      {state.status === 'error' && (
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0 flex-1 text-status-warn">
            <AlertTriangle className="h-4 w-4 shrink-0" />
            <span className="text-[0.8rem] truncate">{state.errorMessage}</span>
          </div>
          <button
            type="button"
            className="inline-flex min-h-10 items-center gap-2 rounded-default border border-border bg-background px-3.5 py-2 text-[0.8rem] font-medium text-foreground transition-colors hover:bg-accent active:bg-accent/80"
            onClick={retry}
          >
            <RotateCcw className="h-3.5 w-3.5" />
            Retry
          </button>
        </div>
      )}
    </div>
  );
}

export function UpdateBanner() {
  return <UpdateBannerView {...useUpdateController()} />;
}

/**
 * Compact main-screen banner that surfaces automatically only when an update is
 * available, downloading, ready to install, or opening the native Android installer.
 */
export function HomeUpdateBanner() {
  const { state, startDownload, installUpdate } = useUpdateController();
  const [dismissedVersion, setDismissedVersion] = useState<string | null>(null);

  const visibleStatus =
    state.status === 'available' ||
    state.status === 'downloading' ||
    state.status === 'ready' ||
    state.status === 'installing';

  if (!visibleStatus) return null;
  if (state.status === 'available' && state.version && dismissedVersion === state.version) {
    return null;
  }

  return (
    <section
      aria-label="App update"
      className="rounded-lg border border-status-ok-border bg-status-ok-bg px-3.5 py-2.5 animate-[fade-in_200ms_ease-out]"
    >
      {state.status === 'available' && (
        <div className="flex items-center justify-between gap-2">
          <div className="min-w-0 flex-1">
            <p className="truncate text-xs font-semibold text-foreground">
              Update v{state.version} available
            </p>
            <p className="truncate text-[11px] text-muted-foreground">
              Download &amp; install inside the app
            </p>
          </div>
          <div className="flex shrink-0 items-center gap-1">
            <button
              type="button"
              onClick={() => void startDownload()}
              className="inline-flex min-h-9 items-center gap-1.5 rounded-default bg-primary px-3 py-1.5 text-xs font-semibold text-primary-foreground transition-opacity hover:opacity-90 active:opacity-80"
            >
              <Download className="h-3.5 w-3.5" />
              Download
            </button>
            <button
              type="button"
              onClick={() => setDismissedVersion(state.version)}
              aria-label="Dismiss update banner"
              className="-mr-1.5 inline-flex h-9 w-9 items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>
      )}

      {state.status === 'downloading' && (
        <div className="space-y-1.5">
          <div className="flex items-center justify-between gap-2">
            <span className="truncate text-xs font-medium text-foreground">
              Downloading v{state.version}…
            </span>
            <span className="shrink-0 text-xs font-semibold tabular-nums text-status-ok">
              {state.percent}%
            </span>
          </div>
          <div className="h-1.5 overflow-hidden rounded-full bg-background/60">
            <div
              className="h-full rounded-full bg-status-ok transition-all duration-300 ease-out"
              style={{ width: `${state.percent}%` }}
            />
          </div>
        </div>
      )}

      {state.status === 'ready' && (
        <div className="flex items-center justify-between gap-2">
          <div className="min-w-0 flex-1">
            <p className="truncate text-xs font-semibold text-foreground">
              Update v{state.version} ready
            </p>
            <p className="truncate text-[11px] text-muted-foreground">Tap Install to update now</p>
          </div>
          <button
            type="button"
            onClick={() => void installUpdate()}
            className="inline-flex min-h-9 shrink-0 items-center gap-1.5 rounded-default bg-primary px-3.5 py-1.5 text-xs font-semibold text-primary-foreground transition-opacity hover:opacity-90 active:opacity-80"
          >
            <Download className="h-3.5 w-3.5" />
            Install
          </button>
        </div>
      )}

      {state.status === 'installing' && (
        <div className="flex items-center gap-2.5 py-0.5 text-foreground">
          <RefreshCw className="h-3.5 w-3.5 animate-spin text-status-ok" />
          <span className="text-xs font-medium">Opening Android installer…</span>
        </div>
      )}
    </section>
  );
}

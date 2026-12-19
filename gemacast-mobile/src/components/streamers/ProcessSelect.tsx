import { useCallback, useEffect, useRef, useState } from 'react';
import { Monitor, Volume2, Settings, ChevronDown, RotateCcw } from 'lucide-react';
import type { AudioSource, ProcessInfo } from '../../core/types';
import { PULL_REFRESH_IGNORE_ATTR } from '../../hooks/use-pull-to-refresh';

type ProcessSelectProps = {
  audioSources: AudioSource[];
  processList: ProcessInfo[];
  currentSource: AudioSource;
  onSourceChange: (source: AudioSource) => void;
  supportsProcessCapture: boolean;
  onRefreshProcesses?: () => Promise<void>;
};

export function ProcessSelect({
  audioSources,
  processList,
  currentSource,
  onSourceChange,
  supportsProcessCapture,
  onRefreshProcesses = async () => undefined,
}: ProcessSelectProps) {
  const [open, setOpen] = useState(false);
  const [closing, setClosing] = useState(false);
  const [search, setSearch] = useState('');
  const [showAllProcesses, setShowAllProcesses] = useState(false);
  const [isRefreshing, setIsRefreshing] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);

  const startClosing = useCallback(() => {
    if (closing) return;
    setClosing(true);
    setTimeout(() => {
      setOpen(false);
      setClosing(false);
      setSearch('');
    }, 150);
  }, [closing]);

  useEffect(() => {
    if (!open || closing) return;
    const handleOutsidePointer = (event: PointerEvent) => {
      if (containerRef.current && !containerRef.current.contains(event.target as Node)) {
        startClosing();
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        startClosing();
      }
    };
    document.addEventListener('pointerdown', handleOutsidePointer);
    document.addEventListener('keydown', handleKeyDown);
    return () => {
      document.removeEventListener('pointerdown', handleOutsidePointer);
      document.removeEventListener('keydown', handleKeyDown);
    };
  }, [open, closing, startClosing]);

  const candidateProcesses = processList.filter((proc) => {
    const lower = proc.name.toLowerCase();
    return lower !== 'gemacast-pc' && lower !== 'gemacast-pc.exe';
  });

  const sortedProcesses = [...candidateProcesses].sort((a, b) => {
    if (a.hasAudioSession !== b.hasAudioSession) {
      return a.hasAudioSession ? -1 : 1;
    }
    return a.name.localeCompare(b.name);
  });

  const filteredProcesses = (() => {
    const q = search.trim().toLowerCase();
    if (q) {
      return sortedProcesses.filter((p) => p.name.toLowerCase().includes(q));
    }
    if (showAllProcesses) {
      return sortedProcesses;
    }
    return sortedProcesses.filter(
      (p) => p.hasAudioSession || (currentSource.type === 'process' && currentSource.pid === p.pid),
    );
  })();

  const currentLabel = (() => {
    if (currentSource.type === 'desktop') {
      return (
        <div className="flex min-w-0 items-center gap-1.5">
          <Monitor className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">Desktop Audio</span>
        </div>
      );
    }
    return (
      <div className="flex min-w-0 items-center gap-1.5">
        {currentSource.hasAudioSession ? (
          <Volume2 className="h-3.5 w-3.5 shrink-0" />
        ) : (
          <Settings className="h-3.5 w-3.5 shrink-0" />
        )}
        <span className="truncate">
          {currentSource.name} (PID: {currentSource.pid})
        </span>
      </div>
    );
  })();

  const handleSelect = (source: AudioSource) => {
    onSourceChange(source);
    startClosing();
  };

  const hasDesktop = audioSources.some((s) => s.type === 'desktop');

  return (
    <div ref={containerRef} className="relative flex w-full items-center gap-2 pt-2">
      <span className="shrink-0 whitespace-nowrap text-xs font-medium text-muted-foreground">
        Source:
      </span>
      <button
        type="button"
        className={`
          flex min-h-10 min-w-0 flex-1 items-center gap-1.5 rounded-default
          border border-border bg-background px-2.5 py-2 text-xs font-medium text-foreground
          transition-colors hover:border-primary focus-visible:border-primary focus-visible:shadow-[0_0_0_1px_var(--color-primary)] focus-visible:outline-none
        `}
        onClick={() => (open ? startClosing() : setOpen(true))}
      >
        <div className="flex min-w-0 flex-1 items-center gap-1.5">{currentLabel}</div>
        <span
          className={`shrink-0 text-muted-foreground transition-transform duration-200 ${open && !closing ? 'rotate-180' : ''}`}
        >
          <ChevronDown className="h-3.5 w-3.5" />
        </span>
      </button>

      {(open || closing) && (
        <div
          // Scrolls its own process list; the streamer list's pull-to-refresh must
          // not claim drags that start in here.
          {...{ [PULL_REFRESH_IGNORE_ATTR]: '' }}
          className={`absolute left-0 right-0 top-full z-50 mt-1 overflow-hidden rounded-default border border-border bg-popover shadow-[0_8px_24px_rgba(0,0,0,0.12),0_2px_8px_rgba(0,0,0,0.08)] ${closing ? 'animate-[fade-out_150ms_ease-in_forwards]' : 'animate-[fade-in_150ms_ease-out]'}`}
        >
          <div className="flex items-stretch border-b border-border">
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search process..."
              className={`
                min-h-10 flex-1 min-w-0 border-none bg-card px-3 py-2 text-xs
                text-card-foreground outline-none focus:bg-secondary
              `}
            />
            <button
              type="button"
              aria-pressed={showAllProcesses}
              className={`
                shrink-0 border-l border-border px-3 text-xs font-medium transition-colors
                ${
                  showAllProcesses
                    ? 'bg-accent text-accent-foreground'
                    : 'bg-transparent text-muted-foreground hover:bg-accent hover:text-card-foreground'
                }
              `}
              onClick={(e) => {
                e.stopPropagation();
                setShowAllProcesses((prev) => !prev);
              }}
            >
              All
            </button>
            <button
              type="button"
              aria-label="Refresh process list"
              className={`
                flex w-10 shrink-0 items-center justify-center border-l border-border bg-transparent
                p-2 text-muted-foreground transition-colors hover:bg-accent hover:text-card-foreground
              `}
              onClick={async (e) => {
                e.stopPropagation();
                if (isRefreshing) return;
                setIsRefreshing(true);
                try {
                  await Promise.all([onRefreshProcesses(), new Promise((r) => setTimeout(r, 600))]);
                } finally {
                  setIsRefreshing(false);
                }
              }}
            >
              <RotateCcw className={`h-3.5 w-3.5 ${isRefreshing ? 'animate-spin' : ''}`} />
            </button>
          </div>

          <div className="max-h-64 min-h-32 overflow-y-auto py-1">
            {hasDesktop && (
              <button
                type="button"
                className={`
                  flex w-full items-center px-3 py-2 text-left text-xs transition-colors
                  ${currentSource.type === 'desktop' ? 'bg-accent text-accent-foreground' : 'hover:bg-secondary'}
                `}
                onClick={() => handleSelect({ type: 'desktop' })}
              >
                <Monitor className="mr-2 h-3.5 w-3.5 shrink-0" /> Desktop Audio
              </button>
            )}

            {filteredProcesses.map((proc) => {
              const isSelected = currentSource.type === 'process' && currentSource.pid === proc.pid;
              const isProcessDisabled = !supportsProcessCapture;
              return (
                <button
                  key={proc.pid}
                  type="button"
                  disabled={isProcessDisabled}
                  title={
                    isProcessDisabled
                      ? 'Per-process capture is not available on this PC'
                      : undefined
                  }
                  className={`
                    flex w-full items-center gap-2 px-3 py-2 text-left text-xs transition-colors
                    ${isProcessDisabled ? 'cursor-not-allowed opacity-40' : ''}
                    ${isSelected && !isProcessDisabled ? 'bg-accent text-accent-foreground' : isProcessDisabled ? '' : 'hover:bg-secondary'}
                  `}
                  onClick={() =>
                    handleSelect({
                      type: 'process',
                      pid: proc.pid,
                      name: proc.name,
                      hasAudioSession: proc.hasAudioSession,
                    })
                  }
                >
                  <span className="w-5 shrink-0">
                    {proc.hasAudioSession ? (
                      <Volume2 className="h-3.5 w-3.5" />
                    ) : (
                      <Settings className="h-3.5 w-3.5 text-muted-foreground" />
                    )}
                  </span>
                  <span className="truncate">{proc.name}</span>
                  <span className="ml-auto shrink-0 text-[10px] text-muted-foreground">
                    PID: {proc.pid}
                  </span>
                </button>
              );
            })}

            {!supportsProcessCapture && filteredProcesses.length > 0 && (
              <p className="border-t border-border px-3 py-2 text-[10px] text-muted-foreground">
                Per-process capture unavailable on this PC
              </p>
            )}

            {filteredProcesses.length === 0 && (
              <p className="px-3 py-2 text-xs text-muted-foreground">
                {search.trim() || showAllProcesses
                  ? 'No processes found'
                  : 'No active audio apps. Tap "All" to show all processes.'}
              </p>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

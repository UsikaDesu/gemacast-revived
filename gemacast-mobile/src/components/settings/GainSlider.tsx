import { useEffect, useRef, useState } from 'react';
import { useSettingsController } from '../../controllers';

const MIN_DB = -24;
const MAX_DB = 12;
const STEP = 0.5;
const DEBOUNCE_MS = 80;

function formatDb(db: number): string {
  if (db === 0) return '±0 dB';
  const sign = db > 0 ? '+' : '';
  return `${sign}${db.toFixed(1)} dB`;
}

export function GainSlider() {
  const { settings, update } = useSettingsController();
  const [dragDb, setDragDb] = useState<number | null>(null);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingValueRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (debounceRef.current) clearTimeout(debounceRef.current);
    };
  }, []);

  const displayedDb = dragDb ?? settings.gainDb;

  const commitGain = (value: number) => {
    if (debounceRef.current) {
      clearTimeout(debounceRef.current);
      debounceRef.current = null;
    }
    pendingValueRef.current = null;
    void update({ gainDb: value }).finally(() => {
      setDragDb((current) => (current === value ? null : current));
    });
  };

  const handleChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const value = parseFloat(e.target.value);
    setDragDb(value);
    pendingValueRef.current = value;

    if (debounceRef.current) clearTimeout(debounceRef.current);
    debounceRef.current = setTimeout(() => {
      debounceRef.current = null;
      const latest = pendingValueRef.current;
      if (latest !== null) {
        pendingValueRef.current = null;
        void update({ gainDb: latest }).finally(() => {
          setDragDb((current) => (current === latest ? null : current));
        });
      }
    }, DEBOUNCE_MS);
  };

  const handleRelease = () => {
    if (pendingValueRef.current !== null) {
      commitGain(pendingValueRef.current);
    } else if (dragDb !== null && debounceRef.current === null) {
      setDragDb(null);
    }
  };

  const handleReset = () => {
    setDragDb(0);
    commitGain(0);
  };

  // Calculate offset ratios (0 to 1)
  const offset = (displayedDb - MIN_DB) / (MAX_DB - MIN_DB);
  const zeroOffset = (0 - MIN_DB) / (MAX_DB - MIN_DB);

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center justify-between">
        <span
          className={`text-sm font-semibold tabular-nums ${
            displayedDb === 0
              ? 'text-muted-foreground'
              : displayedDb > 0
                ? 'text-accent-yellow'
                : 'text-accent-aqua'
          }`}
        >
          {formatDb(displayedDb)}
        </span>
        {displayedDb !== 0 && (
          <button
            type="button"
            className="inline-flex min-h-8 items-center justify-center rounded-default border border-border bg-background px-2.5 py-1 text-xs font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
            onClick={handleReset}
            aria-label="Reset gain to 0 dB"
          >
            Reset
          </button>
        )}
      </div>

      <div className="relative">
        {/* Center mark at 0 dB, accounting for 20px thumb width */}
        <div
          className="absolute top-1/2 h-3 w-px -translate-y-1/2 bg-muted-foreground/40 z-10 pointer-events-none"
          style={{ left: `calc(10px + (100% - 20px) * ${zeroOffset})` }}
        />

        <input
          type="range"
          min={MIN_DB}
          max={MAX_DB}
          step={STEP}
          value={displayedDb}
          onChange={handleChange}
          onPointerUp={handleRelease}
          onTouchEnd={handleRelease}
          onBlur={handleRelease}
          className="gain-slider w-full"
          aria-label="Audio gain"
          style={
            {
              '--fill-pos': `calc(10px + (100% - 20px) * ${offset})`,
              '--zero-pos': `calc(10px + (100% - 20px) * ${zeroOffset})`,
            } as React.CSSProperties
          }
        />
      </div>

      <div className="relative h-4 text-[0.65rem] text-muted-foreground">
        <span className="absolute left-0">{MIN_DB} dB</span>
        <span
          className="absolute -translate-x-1/2"
          style={{ left: `calc(10px + (100% - 20px) * ${zeroOffset})` }}
        >
          0 dB
        </span>
        <span className="absolute right-0">+{MAX_DB} dB</span>
      </div>
    </div>
  );
}

import { useRef, useState } from 'react';
import { CircleCheck, XCircle, TriangleAlert, Info, X, Copy, Check } from 'lucide-react';
import type { Toast as ToastType } from '../../stores/toast-store';
import { useToastStore } from '../../stores/toast-store';

const ICON_MAP: Record<ToastType['type'], React.ReactNode> = {
  success: <CircleCheck className="h-5 w-5 text-status-ok" />,
  error: <XCircle className="h-5 w-5 text-status-lost" />,
  warning: <TriangleAlert className="h-5 w-5 text-status-warn" />,
  info: <Info className="h-5 w-5 text-primary" />,
};

type ToastViewProps = {
  toast: ToastType;
  onDismiss: (id: string) => void;
};

export function ToastView({ toast, onDismiss }: ToastViewProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const [copied, setCopied] = useState(false);

  const isError = toast.type === 'error';

  const handleCopyLog = () => {
    if (!toast.fullLog) return;
    void navigator.clipboard?.writeText(toast.fullLog).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    });
  };

  return (
    <div
      className={`
        pointer-events-auto flex w-full max-w-md items-center gap-3
        rounded-default border
        px-4 py-3 shadow-md
        ${
          toast.closing
            ? 'animate-[toast-slide-out_200ms_ease-in_forwards]'
            : 'animate-[toast-slide-in_300ms_cubic-bezier(0.16,1,0.3,1)_forwards]'
        }
        ${
          isError
            ? 'border-status-lost-border bg-status-lost-bg'
            : 'border-border bg-card text-card-foreground'
        }
      `}
      role="alert"
    >
      <span className="flex shrink-0 items-center justify-center">{ICON_MAP[toast.type]}</span>

      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <span className="text-[0.875rem] font-medium leading-5 wrap-anywhere">{toast.message}</span>
        {isError && toast.fullLog && (
          <button
            type="button"
            className="self-start py-0.5 text-left text-xs font-semibold text-status-lost underline underline-offset-2 hover:opacity-80"
            onClick={() => dialogRef.current?.showModal()}
          >
            Click for details
          </button>
        )}
      </div>

      <button
        type="button"
        className="shrink-0 -mr-2 inline-flex h-10 w-10 items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
        onClick={() => onDismiss(toast.id)}
        aria-label="Close toast"
      >
        <X className="h-4 w-4" />
      </button>

      {isError && toast.fullLog && (
        <dialog
          ref={dialogRef}
          className="fixed inset-0 z-10001 m-auto w-[min(92vw,520px)] rounded-lg border border-border bg-popover p-5 text-popover-foreground shadow-xl backdrop:bg-black/50"
          onClick={(e) => {
            if (e.target === dialogRef.current) dialogRef.current.close();
          }}
        >
          <h3 className="mb-3 text-base font-semibold">Error Details</h3>
          <div className="mb-4 max-h-[50vh] overflow-y-auto rounded-default border border-border bg-background p-3 font-mono text-xs whitespace-pre-wrap break-words text-foreground">
            {toast.fullLog}
          </div>
          <div className="flex gap-2">
            <button
              type="button"
              className="btn btn-secondary flex-1 gap-1.5"
              onClick={handleCopyLog}
            >
              {copied ? (
                <Check className="h-3.5 w-3.5 text-status-ok" />
              ) : (
                <Copy className="h-3.5 w-3.5" />
              )}
              {copied ? 'Copied' : 'Copy'}
            </button>
            <button
              type="button"
              className="btn btn-primary flex-1"
              onClick={() => dialogRef.current?.close()}
            >
              Close
            </button>
          </div>
        </dialog>
      )}
    </div>
  );
}

export function Toast({ toast }: { toast: ToastType }) {
  const dismiss = useToastStore((state) => state.dismiss);
  return <ToastView toast={toast} onDismiss={dismiss} />;
}

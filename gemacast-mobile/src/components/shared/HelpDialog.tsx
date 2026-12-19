import { useRef, useState } from 'react';
import { X } from 'lucide-react';
import { HELP_CONTENT } from '../../core/help-content';

export function HelpDialog({
  activeKey,
  onClose,
  dialogRef,
}: {
  activeKey: string | null;
  onClose: () => void;
  dialogRef: React.RefObject<HTMLDialogElement | null>;
}) {
  const content = activeKey ? HELP_CONTENT[activeKey] : null;

  return (
    <dialog
      ref={dialogRef}
      className="fixed inset-0 z-50 m-auto max-h-[70vh] w-[min(90vw,360px)] overflow-y-auto rounded-lg border border-border bg-popover p-5 text-popover-foreground shadow-xl backdrop:bg-black/50"
      onClick={(e) => {
        if (e.target === dialogRef.current) onClose();
      }}
      onClose={onClose}
    >
      {content && (
        <>
          <div className="mb-2 flex items-center justify-between gap-2">
            <h2 className="text-base font-semibold">{content.title}</h2>
            <button
              type="button"
              className="-mr-2 inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
              onClick={onClose}
              aria-label="Close help"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
          <p className="text-sm text-muted-foreground whitespace-pre-line">{content.body}</p>
        </>
      )}
    </dialog>
  );
}

// eslint-disable-next-line react-refresh/only-export-components
export function useHelpDialog() {
  const [activeHelp, setActiveHelp] = useState<string | null>(null);
  const helpDialogRef = useRef<HTMLDialogElement>(null);

  const openHelp = (key: string) => {
    setActiveHelp(key);
    // showModal() throws on an already-open dialog, and the throw escapes the
    // click handler - tapping a second "?" while one is up would take the whole
    // screen down with it.
    if (!helpDialogRef.current?.open) helpDialogRef.current?.showModal();
  };

  const closeHelp = () => {
    helpDialogRef.current?.close();
    setActiveHelp(null);
  };

  const renderHelpButton = (helpKey: string) => (
    <button
      type="button"
      className="group -mx-1.5 -my-2 ml-0.5 inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-full text-[0.7rem] font-bold text-muted-foreground transition-colors"
      onClick={(e) => {
        e.stopPropagation();
        openHelp(helpKey);
      }}
      aria-label="Help"
    >
      <span className="inline-flex h-5 w-5 items-center justify-center rounded-full border border-border bg-background transition-colors group-hover:border-primary group-hover:bg-primary group-hover:text-primary-foreground">
        ?
      </span>
    </button>
  );

  return {
    activeKey: activeHelp,
    dialogRef: helpDialogRef,
    closeHelp,
    renderHelpButton,
  };
}

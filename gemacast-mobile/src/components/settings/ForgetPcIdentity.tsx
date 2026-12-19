import { Trash2 } from 'lucide-react';
import { usePairedPcController, type PairedPc } from '../../controllers';
import { ConfirmDialog } from '../shared/ConfirmDialog';

type PairedPcListViewProps = {
  pairedPcs: PairedPc[];
  selectedPc: PairedPc | null;
  connectedPcId?: string;
  onSelect: (pc: PairedPc) => void;
  onCancel: () => void;
  onForget: () => void;
};

function formatShortPcId(deviceId: string): string {
  const stripped = deviceId.startsWith('PC_') ? deviceId.slice(3) : deviceId;
  return stripped.slice(0, 8);
}

export function PairedPcListView({
  pairedPcs,
  selectedPc,
  connectedPcId,
  onSelect,
  onCancel,
  onForget,
}: PairedPcListViewProps) {
  return (
    <div className="space-y-2">
      {pairedPcs.length === 0 ? (
        <p className="text-xs text-muted-foreground">No paired PCs</p>
      ) : (
        <div
          className="max-h-40 space-y-1 overflow-y-auto overscroll-contain pr-1"
          role="list"
          aria-label="Paired PCs"
        >
          {pairedPcs.map((pc) => {
            const isConnected = pc.deviceId === connectedPcId;
            const showShortId = pc.deviceName !== pc.deviceId;
            return (
              <div
                key={pc.deviceId}
                className="flex items-center justify-between gap-3 text-sm"
                role="listitem"
              >
                <div className="min-w-0 flex-1">
                  <span className="min-w-0 flex-1 wrap-anywhere leading-snug">{pc.deviceName}</span>
                  {(showShortId || isConnected) && (
                    <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[11px] text-muted-foreground">
                      {showShortId && (
                        <span className="font-mono">#{formatShortPcId(pc.deviceId)}</span>
                      )}
                      {isConnected && (
                        <span className="rounded border border-status-ok-border bg-status-ok-bg px-1.5 py-0.5 text-[10px] font-medium text-status-ok">
                          Connected
                        </span>
                      )}
                    </div>
                  )}
                </div>
                <button
                  type="button"
                  className="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-default text-muted-foreground transition-colors hover:bg-muted hover:text-status-lost"
                  title={`Forget ${pc.deviceName}`}
                  aria-label={`Forget ${pc.deviceName}`}
                  onClick={() => onSelect(pc)}
                >
                  <Trash2 className="h-4 w-4" />
                </button>
              </div>
            );
          })}
        </div>
      )}
      <ConfirmDialog
        open={selectedPc !== null}
        message={
          selectedPc
            ? selectedPc.deviceId === connectedPcId
              ? `Disconnect from and forget ${selectedPc.deviceName}?`
              : `Forget the saved identity for ${selectedPc.deviceName}?`
            : ''
        }
        confirmLabel="Forget"
        onConfirm={onForget}
        onCancel={onCancel}
      />
    </div>
  );
}

export function ForgetPcIdentity() {
  const controller = usePairedPcController();
  return (
    <PairedPcListView
      pairedPcs={controller.pairedPcs}
      selectedPc={controller.selectedPc}
      connectedPcId={controller.connectedPcId}
      onSelect={controller.select}
      onCancel={controller.cancel}
      onForget={() => void controller.forgetSelected()}
    />
  );
}

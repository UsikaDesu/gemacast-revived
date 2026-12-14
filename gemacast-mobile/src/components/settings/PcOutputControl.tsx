import { settingsController } from '../../controllers';
import { useAppStore } from '../../stores/app-store';
import type { PcOutputMode } from '../../core/types';
import { CustomSelect, type SelectOption } from '../shared/CustomSelect';
import { SegmentedControl } from '../shared/SegmentedControl';

const OUTPUT_MODE_OPTIONS: { value: PcOutputMode; label: string }[] = [
  { value: 'normal', label: 'Normal' },
  { value: 'mute_hardware', label: 'Mute PC' },
  { value: 'switch_output_device', label: 'Switch Output' },
];

export function PcOutputControl() {
  const pcSettings = useAppStore((s) => s.pcSettings);
  const connectedStreamer = useAppStore((s) => s.connectedStreamer);

  if (!connectedStreamer || !pcSettings) {
    return null;
  }

  const deviceOptions: SelectOption<string>[] = pcSettings.outputDevices.map((device) => ({
    value: device.id,
    label: device.name,
    description: device.isDefault ? 'Current Windows default' : undefined,
  }));

  const handleModeChange = (mode: PcOutputMode) => {
    let nextTarget = pcSettings.targetDeviceId;
    if (mode === 'switch_output_device' && !nextTarget && pcSettings.outputDevices.length > 0) {
      const preferred =
        pcSettings.outputDevices.find((device) => !device.isDefault) ?? pcSettings.outputDevices[0];
      nextTarget = preferred.id;
    }
    void settingsController.updatePcSettings(mode, nextTarget);
  };

  const handleTargetChange = (deviceId: string) => {
    void settingsController.updatePcSettings(pcSettings.outputMode, deviceId);
  };

  const statusText = pcSettings.switchedToDeviceName
    ? `Active on PC: Output -> ${pcSettings.switchedToDeviceName}`
    : pcSettings.mutedByApp
      ? 'Active on PC: PC speaker muted'
      : 'Synced live with PC app';

  return (
    <div className="space-y-3">
      <SegmentedControl
        name="pc-output-mode"
        value={pcSettings.outputMode}
        onChange={handleModeChange}
        options={OUTPUT_MODE_OPTIONS}
      />

      {pcSettings.outputMode === 'switch_output_device' && (
        <div>
          {deviceOptions.length > 0 ? (
            <CustomSelect
              id="setting-pc-output-device"
              options={deviceOptions}
              value={pcSettings.targetDeviceId ?? deviceOptions[0].value}
              onChange={handleTargetChange}
            />
          ) : (
            <p className="text-xs text-muted-foreground">
              No Windows output devices reported by PC.
            </p>
          )}
        </div>
      )}

      <p className="text-xs text-muted-foreground">{statusText}</p>
    </div>
  );
}

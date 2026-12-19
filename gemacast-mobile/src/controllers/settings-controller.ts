import { useAppStore } from '../stores/app-store';
import { tauriBridge, resolveBitrate } from '../core/tauri-bridge';
import { getPresetConfig } from '../core/presets';
import {
  Status,
  type AppSettings,
  type BitratePreset,
  type PcOutputMode,
  type PresetId,
  type SyncedPhoneSettings,
} from '../core/types';
import { useToastStore } from '../stores/toast-store';

const KNOWN_BITRATE_PRESETS: readonly BitratePreset[] = [
  '10',
  '24',
  '32',
  '64',
  '96',
  '128',
  '256',
  '450',
  '512',
];

function bitrateToPreset(bitrate: number | null): {
  bitratePreset: BitratePreset;
  customBitrateKbps?: number;
} {
  if (bitrate === null) {
    return { bitratePreset: 'raw' };
  }
  const kbps = Math.round(bitrate / 1000);
  const key = String(kbps) as BitratePreset;
  if (KNOWN_BITRATE_PRESETS.includes(key)) {
    return { bitratePreset: key };
  }
  return {
    bitratePreset: 'custom',
    customBitrateKbps: Math.min(512, Math.max(6, kbps)),
  };
}

export class SettingsController {
  async update(patch: Partial<AppSettings>): Promise<boolean> {
    const state = useAppStore.getState();
    const nextSettings = { ...state.settings, ...patch };
    const connectedStreamer =
      (state.status === Status.Connected ||
        state.status === Status.Playing ||
        state.status === Status.Paused) &&
      state.connectedStreamer
        ? state.connectedStreamer
        : null;

    const needsRemoteApply = Boolean(
      connectedStreamer &&
      (patch.bufferPreset !== undefined ||
        patch.customJitterConfig !== undefined ||
        patch.bitratePreset !== undefined ||
        patch.customBitrateKbps !== undefined ||
        patch.exclusiveMode !== undefined ||
        patch.gainDb !== undefined ||
        patch.matchPcVolume !== undefined),
    );

    if (!needsRemoteApply) {
      state.updateSettings(patch);
      return true;
    }

    try {
      if (patch.bufferPreset !== undefined || patch.customJitterConfig !== undefined) {
        const activeConfig = getPresetConfig(
          nextSettings.bufferPreset,
          nextSettings.customJitterConfig,
        );
        await tauriBridge.updateJitterConfig({ jitterConfig: activeConfig });
      }

      if (
        (patch.bitratePreset !== undefined || patch.customBitrateKbps !== undefined) &&
        connectedStreamer
      ) {
        const ip = connectedStreamer.addr.split(':')[0];
        const deviceId = state.deviceInfo.deviceId;
        const bitrate = resolveBitrate(nextSettings.bitratePreset, nextSettings.customBitrateKbps);
        await tauriBridge.changeAudioBitrate({ ip, deviceId, bitrate });
      }

      if (patch.exclusiveMode !== undefined && connectedStreamer) {
        await tauriBridge.restartSession({ exclusiveMode: patch.exclusiveMode });
      }

      if (patch.gainDb !== undefined) {
        await tauriBridge.setAudioGain({ gainDb: patch.gainDb });
      }

      if (patch.matchPcVolume !== undefined) {
        await tauriBridge.setMatchPcVolume({ enabled: patch.matchPcVolume });
      }

      useAppStore.getState().updateSettings(patch);

      if (connectedStreamer) {
        const synced: SyncedPhoneSettings = {};
        if (patch.bufferPreset !== undefined) synced.bufferPreset = nextSettings.bufferPreset;
        if (patch.gainDb !== undefined) synced.gainDb = nextSettings.gainDb;
        if (patch.matchPcVolume !== undefined) synced.matchPcVolume = nextSettings.matchPcVolume;
        if (patch.exclusiveMode !== undefined) {
          synced.exclusiveMode = state.exclusiveSupported && nextSettings.exclusiveMode;
          synced.exclusiveSupported = state.exclusiveSupported;
        }

        if (Object.keys(synced).length > 0) {
          tauriBridge
            .syncPhoneSettings({ settings: synced })
            .catch((e) => console.warn('Failed to sync phone settings:', e));
        }
      }

      return true;
    } catch (error) {
      console.warn('Failed to apply settings', error);
      useToastStore.getState().show('warning', 'Setting was not applied');
      return false;
    }
  }

  async pushCurrentSettingsToPc(): Promise<void> {
    const state = useAppStore.getState();
    const { settings } = state;
    let bitrate: number | null;
    try {
      bitrate = resolveBitrate(settings.bitratePreset, settings.customBitrateKbps);
    } catch {
      bitrate = 128_000;
    }

    try {
      await tauriBridge.syncPhoneSettings({
        settings: {
          source: state.currentAudioSource,
          bitrate,
          bufferPreset: settings.bufferPreset,
          gainDb: settings.gainDb,
          matchPcVolume: settings.matchPcVolume,
          exclusiveMode: state.exclusiveSupported && settings.exclusiveMode,
          exclusiveSupported: state.exclusiveSupported,
        },
      });
    } catch (error) {
      console.warn('Failed to push initial phone settings:', error);
    }
  }

  async applyRemotePhoneSettings(incoming: SyncedPhoneSettings): Promise<void> {
    const state = useAppStore.getState();
    const settingsPatch: Partial<AppSettings> = {};

    if (incoming.source !== undefined) {
      state.setCurrentAudioSource(incoming.source);
    }

    if ('bitrate' in incoming && incoming.bitrate !== undefined) {
      const mapped = bitrateToPreset(incoming.bitrate);
      settingsPatch.bitratePreset = mapped.bitratePreset;
      if (mapped.customBitrateKbps !== undefined) {
        settingsPatch.customBitrateKbps = mapped.customBitrateKbps;
      }
    }

    if (
      incoming.bufferPreset !== undefined &&
      incoming.bufferPreset !== state.settings.bufferPreset
    ) {
      try {
        const config = getPresetConfig(incoming.bufferPreset, state.settings.customJitterConfig);
        await tauriBridge.updateJitterConfig({ jitterConfig: config });
        settingsPatch.bufferPreset = incoming.bufferPreset;
      } catch (error) {
        console.warn('Failed to apply synced buffer preset:', error);
      }
    }

    if (incoming.gainDb !== undefined && Number.isFinite(incoming.gainDb)) {
      const clamped = Math.round(Math.min(12, Math.max(-24, incoming.gainDb)) * 10) / 10;
      if (clamped !== state.settings.gainDb) {
        try {
          await tauriBridge.setAudioGain({ gainDb: clamped });
          settingsPatch.gainDb = clamped;
        } catch (error) {
          console.warn('Failed to apply synced audio gain:', error);
        }
      }
    }

    if (
      incoming.matchPcVolume !== undefined &&
      incoming.matchPcVolume !== state.settings.matchPcVolume
    ) {
      try {
        await tauriBridge.setMatchPcVolume({ enabled: incoming.matchPcVolume });
        settingsPatch.matchPcVolume = incoming.matchPcVolume;
      } catch (error) {
        console.warn('Failed to apply synced matchPcVolume:', error);
      }
    }

    if (
      incoming.exclusiveMode !== undefined &&
      incoming.exclusiveMode !== state.settings.exclusiveMode &&
      state.exclusiveSupported
    ) {
      try {
        await tauriBridge.restartSession({ exclusiveMode: incoming.exclusiveMode });
        settingsPatch.exclusiveMode = incoming.exclusiveMode;
      } catch (error) {
        console.warn('Failed to apply synced exclusiveMode:', error);
      }
    }

    if (Object.keys(settingsPatch).length > 0) {
      useAppStore.getState().updateSettings(settingsPatch);
    }
  }

  async updatePcSettings(
    outputMode: PcOutputMode,
    targetDeviceId: string | null,
  ): Promise<boolean> {
    const state = useAppStore.getState();
    const prev = state.pcSettings;
    if (prev) {
      state.setPcSettings({
        ...prev,
        outputMode,
        targetDeviceId,
      });
    }
    try {
      await tauriBridge.updatePcSettings({ outputMode, targetDeviceId });
      return true;
    } catch (error) {
      console.warn('Failed to update PC output settings:', error);
      if (prev) {
        useAppStore.getState().setPcSettings(prev);
      }
      useToastStore.getState().show('warning', 'Failed to update PC output mode');
      return false;
    }
  }

  setTheme(theme: AppSettings['theme']) {
    useAppStore.getState().updateSettings({ theme });
    document.documentElement.classList.toggle('dark', theme === 'dark');
    document.documentElement.classList.toggle('light', theme === 'light');
    void tauriBridge.setSystemBarsTheme(theme === 'dark').catch(() => undefined);
  }

  requiresNoBufferWarning(): boolean {
    try {
      return localStorage.getItem('gemacast_nobuffer_warning_dismissed') !== 'true';
    } catch {
      return true;
    }
  }

  dismissNoBufferWarning(): void {
    try {
      localStorage.setItem('gemacast_nobuffer_warning_dismissed', 'true');
    } catch {
      // The warning remains enabled when storage is unavailable.
    }
  }

  selectBufferPreset(preset: string): Promise<boolean> {
    const settings = useAppStore.getState().settings;
    if (preset.startsWith('saved-')) {
      const saved = settings.savedPresets[Number.parseInt(preset.replace('saved-', ''), 10)];
      if (!saved) return Promise.resolve(false);
      const config =
        saved.config.staticTargetMs == null ? { ...saved.config, staticTargetMs: 0 } : saved.config;
      return this.update({ bufferPreset: preset, customJitterConfig: config });
    }

    if (preset === 'custom') {
      return this.update({
        bufferPreset: 'custom',
        customJitterConfig: {
          minDepthMs: 25,
          comfortCapMs: 1000,
          peakDecayHalflifeMs: 0,
          resumeThresholdPct: 0.25,
          staticTargetMs: 0,
        },
      });
    }

    return this.update({ bufferPreset: preset as PresetId });
  }

  selectBitrate(preset: BitratePreset): Promise<boolean> {
    return this.update({ bitratePreset: preset });
  }

  applyCustomBitrate(value: string): Promise<boolean> {
    const bitrate = Number(value);
    if (!Number.isInteger(bitrate) || bitrate < 6 || bitrate > 512) {
      return Promise.resolve(false);
    }
    return this.update({ customBitrateKbps: bitrate, bitratePreset: 'custom' });
  }
}

export const settingsController = new SettingsController();

export function useSettingsController() {
  const settings = useAppStore((state) => state.settings);
  return { settings, update: settingsController.update.bind(settingsController) };
}

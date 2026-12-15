import { describe, it, expect, beforeEach } from 'bun:test';
import { renderHook, cleanup } from '@testing-library/react';
import {
  setupInvokeMock,
  invokeCalls,
  makeDeviceInfo,
  makeDiscoveredStreamer,
} from '../__tests__/setup';
import { useAppStore } from '../stores/app-store';
import { Status } from '../core/types';
import { settingsController, useSettingsController } from './settings-controller';

const useSettings = useSettingsController;

beforeEach(() => {
  cleanup();
  localStorage.clear();
  setupInvokeMock({
    set_match_pc_volume: undefined,
    set_audio_gain: undefined,
    update_jitter_config: undefined,
    restart_session: undefined,
    sync_phone_settings: undefined,
    update_pc_settings: undefined,
  });
  useAppStore.getState().init(makeDeviceInfo());
});

function connected() {
  useAppStore.getState().patch({
    connectedStreamer: makeDiscoveredStreamer(),
    status: Status.Connected,
  });
}

describe('useSettings matchPcVolume', () => {
  it('stores the choice without an IPC call while nothing is connected', async () => {
    const { result } = renderHook(() => useSettings());

    await result.current.update({ matchPcVolume: true });

    expect(useAppStore.getState().settings.matchPcVolume).toBe(true);
    expect(invokeCalls.some((c) => c.cmd === 'set_match_pc_volume')).toBe(false);
  });

  it('pushes the choice to the session while connected', async () => {
    connected();
    const { result } = renderHook(() => useSettings());

    await result.current.update({ matchPcVolume: true });

    const call = invokeCalls.find((c) => c.cmd === 'set_match_pc_volume');
    expect(call?.args).toEqual({ enabled: true });
    expect(useAppStore.getState().settings.matchPcVolume).toBe(true);
  });

  it('leaves the setting untouched when the session rejects it', async () => {
    setupInvokeMock({
      set_match_pc_volume: () => {
        throw new Error('denied');
      },
    });
    connected();
    const { result } = renderHook(() => useSettings());

    const applied = await result.current.update({ matchPcVolume: true });

    expect(applied).toBe(false);
    expect(useAppStore.getState().settings.matchPcVolume).toBe(false);
  });
});

describe('bidirectional settings sync', () => {
  it('syncs phone-local settings changes to the PC when connected', async () => {
    connected();
    const { result } = renderHook(() => useSettings());

    await result.current.update({ gainDb: 3.5, matchPcVolume: true });

    const syncCall = invokeCalls.find((c) => c.cmd === 'sync_phone_settings');
    expect(syncCall?.args).toEqual({
      settings: { gainDb: 3.5, matchPcVolume: true },
    });
  });

  it('applies remote phone settings from PC without echoing back', async () => {
    connected();
    await settingsController.applyRemotePhoneSettings({
      source: { type: 'process', pid: 42, name: 'chrome' },
      bitrate: null,
      bufferPreset: 'fast',
      gainDb: -4.5,
      matchPcVolume: true,
      exclusiveMode: false,
    });

    const state = useAppStore.getState();
    expect(state.currentAudioSource).toEqual({ type: 'process', pid: 42, name: 'chrome' });
    expect(state.settings.bitratePreset).toBe('raw');
    expect(state.settings.bufferPreset).toBe('fast');
    expect(state.settings.gainDb).toBe(-4.5);
    expect(state.settings.matchPcVolume).toBe(true);
    expect(state.settings.exclusiveMode).toBe(false);

    expect(invokeCalls.some((c) => c.cmd === 'update_jitter_config')).toBe(true);
    expect(invokeCalls.some((c) => c.cmd === 'set_audio_gain')).toBe(true);
    expect(invokeCalls.some((c) => c.cmd === 'set_match_pc_volume')).toBe(true);
    expect(invokeCalls.some((c) => c.cmd === 'restart_session')).toBe(true);
    expect(invokeCalls.some((c) => c.cmd === 'sync_phone_settings')).toBe(false);
    expect(invokeCalls.some((c) => c.cmd === 'change_audio_bitrate')).toBe(false);
  });

  it('reports exclusiveSupported=false and exclusiveMode=false to PC on unsupported phones', async () => {
    connected();
    useAppStore.getState().setExclusiveSupported(false);

    await settingsController.pushCurrentSettingsToPc();

    const syncCall = invokeCalls.find((c) => c.cmd === 'sync_phone_settings');
    expect(syncCall?.args).toMatchObject({
      settings: {
        exclusiveMode: false,
        exclusiveSupported: false,
      },
    });
  });

  it('ignores remote exclusiveMode enable when phone does not support it', async () => {
    connected();
    useAppStore.getState().updateSettings({ exclusiveMode: false });
    useAppStore.getState().setExclusiveSupported(false);

    await settingsController.applyRemotePhoneSettings({ exclusiveMode: true });

    expect(useAppStore.getState().settings.exclusiveMode).toBe(false);
    expect(invokeCalls.some((c) => c.cmd === 'restart_session')).toBe(false);
  });

  it('updates PC output settings and rolls back on IPC error', async () => {
    useAppStore.getState().setPcSettings({
      outputMode: 'normal',
      targetDeviceId: null,
      mutedByApp: false,
      switchedToDeviceName: null,
      outputDevices: [{ id: 'vb-1', name: 'CABLE Input', isDefault: false }],
    });

    const ok = await settingsController.updatePcSettings('switch_output_device', 'vb-1');
    expect(ok).toBe(true);
    expect(useAppStore.getState().pcSettings?.outputMode).toBe('switch_output_device');
    expect(useAppStore.getState().pcSettings?.targetDeviceId).toBe('vb-1');
    expect(invokeCalls.find((c) => c.cmd === 'update_pc_settings')?.args).toEqual({
      outputMode: 'switch_output_device',
      targetDeviceId: 'vb-1',
    });

    setupInvokeMock({
      update_pc_settings: () => {
        throw new Error('disconnected');
      },
    });
    const failed = await settingsController.updatePcSettings('mute_hardware', null);
    expect(failed).toBe(false);
    expect(useAppStore.getState().pcSettings?.outputMode).toBe('switch_output_device');
  });
});

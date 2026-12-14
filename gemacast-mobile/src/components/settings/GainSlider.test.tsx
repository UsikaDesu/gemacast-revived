import { describe, it, expect, beforeEach } from 'bun:test';
import { render, screen, fireEvent, cleanup, act } from '@testing-library/react';
import {
  setupInvokeMock,
  invokeCalls,
  makeDeviceInfo,
  makeDiscoveredStreamer,
} from '../../__tests__/setup';
import { useAppStore } from '../../stores/app-store';
import { Status } from '../../core/types';
import { GainSlider } from './GainSlider';

beforeEach(() => {
  cleanup();
  localStorage.clear();
  setupInvokeMock({
    set_audio_gain: undefined,
    sync_phone_settings: undefined,
  });
  useAppStore.getState().init(makeDeviceInfo());
});

describe('GainSlider', () => {
  it('updates displayed value live when PC syncs a new gainDb', () => {
    render(<GainSlider />);
    expect(screen.getByText('±0 dB')).toBeTruthy();

    act(() => {
      useAppStore.getState().updateSettings({ gainDb: -6.5 });
    });

    expect(screen.getByText('-6.5 dB')).toBeTruthy();
    const slider = screen.getByLabelText('Audio gain') as HTMLInputElement;
    expect(slider.value).toBe('-6.5');
  });

  it('commits gain change and syncs to PC on release', async () => {
    useAppStore.getState().patch({
      connectedStreamer: makeDiscoveredStreamer(),
      status: Status.Connected,
    });

    render(<GainSlider />);
    const slider = screen.getByLabelText('Audio gain');

    fireEvent.change(slider, { target: { value: '4.5' } });
    fireEvent.pointerUp(slider);

    await Promise.resolve();
    await Promise.resolve();

    expect(invokeCalls.find((c) => c.cmd === 'set_audio_gain')?.args).toEqual({ gainDb: 4.5 });
    expect(invokeCalls.find((c) => c.cmd === 'sync_phone_settings')?.args).toEqual({
      settings: { gainDb: 4.5 },
    });
  });
});

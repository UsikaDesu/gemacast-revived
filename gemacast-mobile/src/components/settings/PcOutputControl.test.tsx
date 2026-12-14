import { describe, it, expect, beforeEach } from 'bun:test';
import { render, fireEvent, cleanup } from '@testing-library/react';
import {
  setupInvokeMock,
  invokeCalls,
  makeDeviceInfo,
  makeDiscoveredStreamer,
} from '../../__tests__/setup';
import { useAppStore } from '../../stores/app-store';
import { PcOutputControl } from './PcOutputControl';

beforeEach(() => {
  cleanup();
  localStorage.clear();
  setupInvokeMock({ update_pc_settings: undefined });
  useAppStore.getState().init(makeDeviceInfo());
});

describe('PcOutputControl', () => {
  it('renders nothing when disconnected', () => {
    const { container } = render(<PcOutputControl />);
    expect(container.firstChild).toBeNull();
  });

  it('renders live status and sends PC output mode changes', () => {
    useAppStore.getState().patch({
      connectedStreamer: makeDiscoveredStreamer(),
      pcSettings: {
        outputMode: 'normal',
        targetDeviceId: null,
        mutedByApp: false,
        switchedToDeviceName: null,
        outputDevices: [
          { id: 'spk-1', name: 'Speakers (Realtek)', isDefault: true },
          { id: 'vb-1', name: 'CABLE Input (VB-Audio)', isDefault: false },
        ],
      },
    });

    const { getByText } = render(<PcOutputControl />);
    expect(getByText('Synced live with PC app')).toBeTruthy();

    fireEvent.click(getByText('Switch Output'));

    expect(invokeCalls.find((c) => c.cmd === 'update_pc_settings')?.args).toEqual({
      outputMode: 'switch_output_device',
      targetDeviceId: 'vb-1',
    });
  });
});

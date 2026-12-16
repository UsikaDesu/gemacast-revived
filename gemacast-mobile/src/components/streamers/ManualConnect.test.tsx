import { describe, it, expect, beforeEach } from 'bun:test';
import { render, screen, fireEvent, cleanup } from '@testing-library/react';
import { useAppStore } from '../../stores/app-store';
import { Status } from '../../core/types';
import { setupInvokeMock } from '../../__tests__/setup';
import { manualConnectionController } from '../../controllers/manual-connection-controller';
import { ManualConnect } from './ManualConnect';

beforeEach(() => {
  cleanup();
  useAppStore.getState().init({
    deviceId: 'test',
    deviceName: 'Test',
    ip: '127.0.0.1',
  });
});

function expandAndRender() {
  render(<ManualConnect />);
  // Expand the collapsible to reveal the input + connect button
  fireEvent.click(screen.getByText('Connect by Address'));
}

describe('ManualConnect', () => {
  it('renders collapsed header and Scan QR button', () => {
    render(<ManualConnect />);
    expect(screen.getByText('Connect by Address')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Scan QR' })).toBeTruthy();
  });

  it('parses gemacast QR payloads with prioritized IPs and host name', () => {
    expect(
      manualConnectionController.parseQrPayload(
        'gemacast://connect?ips=192.168.1.4,192.168.56.1,127.0.0.1&name=Usika%20PC',
      ),
    ).toEqual({
      ips: ['192.168.1.4', '192.168.56.1'],
      name: 'Usika PC',
    });

    expect(manualConnectionController.parseQrPayload('192.168.1.4')).toEqual({
      ips: ['192.168.1.4'],
    });

    expect(manualConnectionController.parseQrPayload('https://example.com')).toBeNull();
  });

  it('reuses an already-discovered PC profile when scanning QR instead of duplicating it', async () => {
    setupInvokeMock({
      probe_streamer: undefined,
      connect_to_streamer: undefined,
      establish_websocket: undefined,
      get_audio_sources: {
        sources: [{ type: 'desktop' }],
        capabilities: { supportsProcessCapture: true, supportsVolumeSync: true },
      },
      get_process_list: [],
      sync_phone_settings: undefined,
      start_audio_playback: undefined,
    });

    const discovered = {
      deviceId: 'real-pc-id',
      deviceName: 'Usika',
      addr: '192.168.1.4:23555',
      isOffline: false,
    };
    useAppStore.getState().setDiscoveredStreamers([discovered]);

    const ok = await manualConnectionController.connectFromQrPayload(
      'gemacast://connect?ips=192.168.1.4&name=Usika',
    );
    expect(ok).toBe(true);

    const state = useAppStore.getState();
    expect(state.discoveredStreamers).toHaveLength(1);
    expect(state.discoveredStreamers[0].deviceId).toBe('real-pc-id');
    expect(state.connectedStreamer?.deviceId).toBe('real-pc-id');
  });

  it('uses real PC deviceId and hostname from probeStreamer on QR connect', async () => {
    setupInvokeMock({
      probe_streamer: {
        deviceId: 'PC_REAL_SHA256_ID',
        streamerName: 'Usika Workstation',
        isOffline: false,
      },
      connect_to_streamer: undefined,
      establish_websocket: undefined,
      get_audio_sources: {
        sources: [{ type: 'desktop' }],
        capabilities: { supportsProcessCapture: true, supportsVolumeSync: true },
      },
      get_process_list: [],
      sync_phone_settings: undefined,
      start_audio_playback: undefined,
      get_paired_pc_ids: ['PC_REAL_SHA256_ID'],
    });

    const ok = await manualConnectionController.connectFromQrPayload(
      'gemacast://connect?ips=192.168.1.4&name=Usika',
    );
    expect(ok).toBe(true);

    const state = useAppStore.getState();
    expect(state.discoveredStreamers).toHaveLength(1);
    expect(state.discoveredStreamers[0].deviceId).toBe('PC_REAL_SHA256_ID');
    expect(state.discoveredStreamers[0].deviceName).toBe('Usika Workstation');
    expect(state.connectedStreamer?.deviceId).toBe('PC_REAL_SHA256_ID');
  });

  it('upgrades manual entry to real deviceId without duplicating when discovery arrives', () => {
    const manual = {
      deviceId: 'manual-192.168.1.4',
      deviceName: 'Usika',
      addr: '192.168.1.4:23555',
      isOffline: false,
    };
    useAppStore.getState().patch({
      discoveredStreamers: [manual],
      connectedStreamer: manual,
      lastConnectedStreamer: manual,
      status: Status.Connected,
    });

    useAppStore.getState().updateDiscoveredStreamer({
      deviceId: 'real-pc-id',
      deviceName: 'Usika PC',
      addr: '192.168.1.4:23555',
      isOffline: false,
    });

    const state = useAppStore.getState();
    expect(state.discoveredStreamers).toHaveLength(1);
    expect(state.discoveredStreamers[0].deviceId).toBe('real-pc-id');
    expect(state.discoveredStreamers[0].deviceName).toBe('Usika PC');
    expect(state.connectedStreamer?.deviceId).toBe('real-pc-id');
    expect(state.lastConnectedStreamer?.deviceId).toBe('real-pc-id');
  });

  it('renders input and connect button when expanded', () => {
    expandAndRender();
    expect(screen.getByPlaceholderText('192.xx.xx.xx')).toBeTruthy();
    expect(screen.getByText('Connect')).toBeTruthy();
  });

  it('disables connect button when input is empty', () => {
    expandAndRender();
    const buttons = screen
      .getAllByRole('button')
      .filter((b) => b.textContent?.trim() === 'Connect');
    expect(buttons[0].hasAttribute('disabled')).toBe(true);
  });

  it('enables connect button when input has text', () => {
    expandAndRender();
    const input = screen.getByPlaceholderText('192.xx.xx.xx');
    fireEvent.change(input, { target: { value: '10.0.0.1' } });
    const buttons = screen
      .getAllByRole('button')
      .filter((b) => b.textContent?.trim() === 'Connect');
    expect(buttons[0].hasAttribute('disabled')).toBe(false);
  });

  it('disables input when loading a manual connection', () => {
    useAppStore.getState().patch({ isLoading: true, connectingStreamerId: 'manual-10.0.0.1' });
    expandAndRender();
    const input = screen.getByPlaceholderText('192.xx.xx.xx');
    expect(input.hasAttribute('disabled')).toBe(true);
  });

  describe('visibility', () => {
    // The card is a way to reach a PC discovery missed, so it is dead weight
    // once a stream is running — but it must stay up through every state where
    // the user might still need to reach something.
    it.each([
      ['Connected', Status.Connected],
      ['Playing', Status.Playing],
      ['Paused', Status.Paused],
      ['Reconnecting', Status.Reconnecting],
    ])('renders nothing when %s', (_name, status) => {
      useAppStore.getState().setStatus(status);
      const { container } = render(<ManualConnect />);
      expect(container.innerHTML).toBe('');
    });

    it.each([
      ['Idle', Status.Idle],
      ['Listening', Status.Listening],
      ['Connecting', Status.Connecting],
    ])('stays visible when %s', (_name, status) => {
      useAppStore.getState().setStatus(status);
      render(<ManualConnect />);
      expect(screen.getByText('Connect by Address')).toBeTruthy();
    });

    it('comes back after disconnecting', () => {
      useAppStore.getState().setStatus(Status.Playing);
      const { container, rerender } = render(<ManualConnect />);
      expect(container.innerHTML).toBe('');

      useAppStore.getState().setStatus(Status.Listening);
      rerender(<ManualConnect />);
      expect(screen.getByText('Connect by Address')).toBeTruthy();
    });
  });
});

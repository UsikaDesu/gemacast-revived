import { useState } from 'react';
import { useAppStore } from '../stores/app-store';
import { useToastStore } from '../stores/toast-store';
import { tauriBridge } from '../core/tauri-bridge';
import { connectionController } from './connection-controller';
import { Ports } from '../core/constants';

export interface ParsedQrConnectPayload {
  ips: string[];
  name?: string;
}

/**
 * Hook that encapsulates the "connect by IP address" and "scan QR code" business logic:
 * - IP / QR payload validation
 * - Reachability probe (tries prioritized PC IPs from QR)
 * - Manual streamer creation
 * - Connect/disconnect orchestration
 * - Discovery list mutation
 *
 * The ManualConnect component becomes a pure form renderer.
 */
export class ManualConnectionController {
  isValidAddress(address: string): boolean {
    const octets = address.split('.');
    const validIpv4 =
      octets.length === 4 &&
      octets.every((octet) => /^(0|[1-9]\d{0,2})$/.test(octet) && Number(octet) <= 255);
    const first = Number(octets[0]);
    const last = Number(octets[3]);
    const forbidden =
      first === 0 || first === 127 || first >= 224 || (first === 255 && last === 255);
    return validIpv4 && !forbidden;
  }

  parseQrPayload(raw: string): ParsedQrConnectPayload | null {
    const trimmed = raw.trim();
    if (!trimmed) return null;

    if (this.isValidAddress(trimmed)) {
      return { ips: [trimmed] };
    }

    if (!trimmed.toLowerCase().startsWith('gemacast://')) {
      return null;
    }

    let url: URL;
    try {
      url = new URL(trimmed);
    } catch {
      return null;
    }

    const candidates: string[] = [];
    const ipsParam = url.searchParams.get('ips');
    if (ipsParam) {
      for (const part of ipsParam.split(',')) {
        candidates.push(part.trim());
      }
    }
    const singleIp = url.searchParams.get('ip');
    if (singleIp) {
      candidates.push(singleIp.trim());
    }

    const validIps: string[] = [];
    for (const candidate of candidates) {
      if (this.isValidAddress(candidate) && !validIps.includes(candidate)) {
        validIps.push(candidate);
      }
    }
    if (validIps.length === 0) {
      return null;
    }

    const rawName = url.searchParams.get('name')?.trim();
    return {
      ips: validIps,
      name: rawName && rawName.length > 0 ? rawName : undefined,
    };
  }

  private async connectReachableAddress(
    address: string,
    displayName?: string,
    probed?: { deviceId?: string; streamerName?: string } | null,
  ): Promise<boolean> {
    const currentState = useAppStore.getState();
    const probedDeviceId = probed?.deviceId?.trim() || undefined;
    const probedName = probed?.streamerName?.trim() || undefined;

    const existingStreamer = currentState.discoveredStreamers.find(
      (streamer) =>
        (probedDeviceId !== undefined && streamer.deviceId === probedDeviceId) ||
        streamer.addr.split(':')[0] === address,
    );

    const targetStreamer = existingStreamer
      ? {
          ...existingStreamer,
          deviceId:
            existingStreamer.deviceId.startsWith('manual-') && probedDeviceId
              ? probedDeviceId
              : existingStreamer.deviceId,
          deviceName: probedName ?? displayName ?? existingStreamer.deviceName,
          addr: `${address}:${Ports.DISCOVERY}`,
          isOffline: false,
        }
      : {
          deviceId: probedDeviceId ?? `manual-${address}`,
          deviceName: probedName ?? displayName ?? `Manual: ${address}`,
          addr: `${address}:${Ports.DISCOVERY}`,
          isOffline: false,
        };

    const previousStreamer = currentState.connectedStreamer;
    const switchingPc =
      previousStreamer !== null &&
      previousStreamer.deviceId !== targetStreamer.deviceId &&
      previousStreamer.addr.split(':')[0] !== address;

    if (switchingPc) {
      await connectionController.disconnect(true);
    }

    const result = await connectionController.connect(targetStreamer);
    if (result.ok) {
      const state = useAppStore.getState();
      const withoutDuplicate = state.discoveredStreamers.filter(
        (streamer) =>
          streamer.deviceId !== targetStreamer.deviceId && streamer.addr.split(':')[0] !== address,
      );
      state.setDiscoveredStreamers([targetStreamer, ...withoutDuplicate]);
      return true;
    }

    if (previousStreamer && switchingPc) {
      const restored = await connectionController.connect(previousStreamer);
      if (!restored.ok) {
        useToastStore.getState().show('warning', 'Could not restore the previous stream');
      }
    }
    return false;
  }

  async connect(address: string): Promise<boolean> {
    if (!this.isValidAddress(address)) {
      useToastStore.getState().show('warning', 'Invalid IP address');
      return false;
    }

    useAppStore.getState().patch({ isLoading: true });
    let probed: { deviceId?: string; streamerName?: string } | undefined;
    try {
      probed = await tauriBridge.probeStreamer({
        ip: address,
        deviceId: useAppStore.getState().deviceInfo.deviceId,
      });
    } catch {
      useToastStore.getState().show('warning', 'This IP is unreachable');
      useAppStore.getState().patch({ isLoading: false });
      return false;
    }

    return this.connectReachableAddress(address, undefined, probed);
  }

  async connectFromQrPayload(raw: string): Promise<boolean> {
    const parsed = this.parseQrPayload(raw);
    if (!parsed) {
      useToastStore.getState().show('warning', 'Invalid Gemacast QR code');
      return false;
    }

    useAppStore.getState().patch({ isLoading: true });
    const deviceId = useAppStore.getState().deviceInfo.deviceId;
    let reachableIp: string | null = null;
    let probed: { deviceId?: string; streamerName?: string } | undefined;

    for (const candidateIp of parsed.ips) {
      try {
        probed = await tauriBridge.probeStreamer({ ip: candidateIp, deviceId });
        reachableIp = candidateIp;
        break;
      } catch {
        // Try the next candidate IP in priority order.
      }
    }

    if (!reachableIp) {
      useToastStore.getState().show('warning', 'PC from QR code is unreachable on this network');
      useAppStore.getState().patch({ isLoading: false });
      return false;
    }

    return this.connectReachableAddress(reachableIp, parsed.name, probed);
  }
}

export const manualConnectionController = new ManualConnectionController();

export function useManualConnectionController() {
  const [ip, setIp] = useState('');
  const [isProbing, setIsProbing] = useState(false);
  const [isScanningQr, setIsScanningQr] = useState(false);
  const isLoading = useAppStore((s) => s.isLoading);
  const connectingStreamerId = useAppStore((s) => s.connectingStreamerId);

  const isManualConnecting =
    isProbing || Boolean(isLoading && connectingStreamerId?.startsWith('manual-'));

  const handleConnect = async () => {
    const trimmed = ip.trim();
    if (!trimmed) return;

    setIsProbing(true);
    try {
      const connected = await manualConnectionController.connect(trimmed);
      if (connected) setIp('');
    } finally {
      setIsProbing(false);
    }
  };

  const handleScanQr = async () => {
    if (isLoading || isProbing || isScanningQr) return;
    setIsScanningQr(true);
    try {
      const scanned = await tauriBridge.scanQrCode();
      if (!scanned) return;
      setIsProbing(true);
      await manualConnectionController.connectFromQrPayload(scanned);
    } catch (error) {
      console.warn('QR scan failed:', error);
      useToastStore.getState().show('warning', 'Could not open QR scanner');
    } finally {
      setIsProbing(false);
      setIsScanningQr(false);
    }
  };

  return {
    ip,
    setIp,
    isLoading: isManualConnecting,
    isScanningQr,
    handleConnect,
    handleScanQr,
    isDisabled: isLoading || !ip.trim() || isProbing || isScanningQr,
    isScanDisabled: isLoading || isProbing || isScanningQr,
  };
}

import { beforeEach, describe, expect, it } from 'bun:test';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { setupInvokeMock } from '../../__tests__/setup';
import { useUpdateStore } from '../../stores/update-store';
import { HomeUpdateBanner } from './UpdateBanner';

beforeEach(() => {
  cleanup();
  setupInvokeMock();
  useUpdateStore.getState().reset();
});

describe('HomeUpdateBanner', () => {
  it('renders nothing when idle or up-to-date', () => {
    const { container, rerender } = render(<HomeUpdateBanner />);
    expect(container.innerHTML).toBe('');

    useUpdateStore.getState().setUpToDate();
    rerender(<HomeUpdateBanner />);
    expect(container.innerHTML).toBe('');
  });

  it('shows Download action and dismiss button when an update is available', () => {
    useUpdateStore.getState().setAvailable('0.7.2', 'https://example.com/app.apk', 'a'.repeat(64));
    render(<HomeUpdateBanner />);

    expect(screen.getByText('Update v0.7.2 available')).toBeTruthy();
    expect(screen.getByRole('button', { name: /Download/i })).toBeTruthy();

    fireEvent.click(screen.getByLabelText('Dismiss update banner'));
    expect(screen.queryByText('Update v0.7.2 available')).toBeNull();
  });

  it('shows download progress percentage while downloading', () => {
    useUpdateStore.getState().setAvailable('0.7.2', 'https://example.com/app.apk', 'a'.repeat(64));
    useUpdateStore.getState().setDownloading(48);
    render(<HomeUpdateBanner />);

    expect(screen.getByText(/Downloading v0\.7\.2/)).toBeTruthy();
    expect(screen.getByText('48%')).toBeTruthy();
  });

  it('shows Install button when APK is downloaded and ready', () => {
    useUpdateStore.getState().setReady('0.7.2', '/cache/updates/gemacast-update.apk');
    render(<HomeUpdateBanner />);

    expect(screen.getByText('Update v0.7.2 ready')).toBeTruthy();
    expect(screen.getByRole('button', { name: /Install/i })).toBeTruthy();
  });
});

import { DeviceInfo } from '../device/DeviceInfo';
import { StreamerList } from '../streamers/StreamerList';
import { ManualConnect } from '../streamers/ManualConnect';
import { ConnectionReadout } from '../latency/ConnectionReadout';
import { ToastContainer } from '../feedback/ToastContainer';
import { SettingsDrawer } from '../settings/SettingsDrawer';
import { HomeUpdateBanner } from '../settings/UpdateBanner';
import { useWakeLock } from '../../hooks/use-wake-lock';
import { useAppStore } from '../../stores/app-store';

export function AppShell() {
  const keepScreenOn = useAppStore((s) => s.settings.keepScreenOn);
  useWakeLock(keepScreenOn);

  return (
    <>
      <ToastContainer />

      <main
        className="mx-auto flex h-dvh max-w-lg flex-col gap-5 px-5 overflow-hidden"
        style={{
          paddingTop: 'calc(1.25rem + env(safe-area-inset-top, 0px))',
          paddingBottom: 'calc(1.5rem + env(safe-area-inset-bottom, 0px))',
        }}
      >
        <header className="grid grid-cols-[2.75rem_minmax(0,1fr)_2.75rem] items-start gap-2">
          <div className="flex items-center justify-start pt-0.5">
            <SettingsDrawer inline />
          </div>
          <DeviceInfo />
          <span aria-hidden="true" />
        </header>

        {/* Only shown when an in-app update is available, downloading, or ready. */}
        <HomeUpdateBanner />

        {/* Hidden unless there is a live session to report on. */}
        <ConnectionReadout />

        <ManualConnect />
        <StreamerList />
      </main>
    </>
  );
}

import { Status, type DiscoveredStreamer } from '../../core/types';
import { useStreamerListController } from '../../controllers';
import { usePullToRefresh } from '../../hooks/use-pull-to-refresh';
import { StreamerCard } from './StreamerCard';
import { EmptyState } from './EmptyState';
import { PullToRefreshIndicator } from './PullToRefreshIndicator';

const PULL_THRESHOLD = 64;

export function StreamerList() {
  const controller = useStreamerListController();

  const {
    ref: scrollRef,
    pull,
    refreshing,
  } = usePullToRefresh<HTMLDivElement>({
    onRefresh: () => controller.refreshStreamers().then(() => undefined),
    threshold: PULL_THRESHOLD,
  });

  const renderCard = (streamer: DiscoveredStreamer) => {
    const isConnected = controller.connectedStreamer?.deviceId === streamer.deviceId;
    const isConnecting =
      controller.status === Status.Connecting &&
      controller.connectingStreamerId === streamer.deviceId;
    const isPlaying =
      isConnected &&
      (controller.status === Status.Playing || controller.status === Status.Connected);

    return (
      <StreamerCard
        key={streamer.deviceId}
        streamer={streamer}
        isConnected={isConnected}
        isConnecting={isConnecting}
        isPlaying={isPlaying}
        isLoading={controller.isLoading && (isConnected || isConnecting)}
        isDisabled={controller.isLoading || controller.status === Status.Connecting}
        audioSources={isConnected ? controller.audioSources : []}
        processList={isConnected ? controller.processList : []}
        streamerCapabilities={isConnected ? controller.streamerCapabilities : null}
        currentSource={isConnected ? controller.currentAudioSource : { type: 'desktop' }}
        onToggle={() => void controller.toggleConnection(streamer, isConnected)}
        onPlayPause={() => void controller.togglePlayback()}
        onSourceChange={(source) => void controller.changeAudioSource(source)}
        onRefreshProcesses={() => controller.refreshProcessList(streamer)}
      />
    );
  };

  return (
    <section className="relative flex-1 min-h-0 flex flex-col overflow-hidden">
      <PullToRefreshIndicator pull={pull} refreshing={refreshing} threshold={PULL_THRESHOLD} />

      <div
        ref={scrollRef}
        className="flex-1 min-h-0 overflow-y-auto overscroll-contain hide-scrollbar"
      >
        <div
          style={{
            transform: `translateY(${refreshing ? PULL_THRESHOLD : pull}px)`,
            transition: pull > 0 || refreshing ? 'none' : 'transform 200ms ease',
          }}
        >
          <div className="flex flex-col gap-4 pb-4" aria-label="Discovered streamers">
            {controller.isEmpty ? (
              <EmptyState />
            ) : (
              <>
                {controller.knownStreamers.length > 0 && (
                  <div className="flex flex-col gap-2">
                    <div className="flex items-center justify-between px-1">
                      <span className="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                        Known Devices
                      </span>
                      <span className="text-[11px] text-muted-foreground">
                        {controller.knownStreamers.length}
                      </span>
                    </div>
                    <ul className="flex flex-col gap-2" aria-label="Known devices">
                      {controller.knownStreamers.map(renderCard)}
                    </ul>
                  </div>
                )}

                {controller.unknownStreamers.length > 0 && (
                  <div
                    className={`flex flex-col gap-2 ${controller.knownStreamers.length > 0 ? 'border-t border-border/60 pt-4' : ''}`}
                  >
                    <div className="flex items-center justify-between px-1">
                      <span className="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                        Unknown Devices
                      </span>
                      <span className="text-[11px] text-muted-foreground">
                        {controller.unknownStreamers.length}
                      </span>
                    </div>
                    <ul className="flex flex-col gap-2" aria-label="Unknown devices">
                      {controller.unknownStreamers.map(renderCard)}
                    </ul>
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}

type DeviceInfoViewProps = {
  deviceName: string;
  ip: string;
};

export function DeviceInfoView({ deviceName, ip }: DeviceInfoViewProps) {
  return (
    <section className="flex flex-col items-center gap-0.5 px-1 text-center">
      <h1 className="max-w-full truncate text-2xl font-medium text-foreground">{deviceName}</h1>
      <span className="shrink-0 text-sm font-medium text-muted-foreground">IP: {ip}</span>
    </section>
  );
}

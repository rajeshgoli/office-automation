import React, { useCallback, useEffect, useState } from 'react';
import {
  HouseLock,
  HouseSensor,
  HouseSnapshot,
  HouseZone,
  HouseZoneSettings,
  fetchHouse,
  renameHouseSensor,
  resumeHouseZone,
  setHouseDoorLock,
  setHouseZoneMode,
  updateHouseZoneSettings,
} from './api';

const POLL_MS = 15_000;
const MODES = ['off', 'heat', 'cool', 'auto'] as const;

const toF = (c: number | null | undefined) => (c == null ? null : c * 9 / 5 + 32);
const fmtF = (c: number | null | undefined, digits = 1) => {
  const f = toF(c);
  return f == null ? '—' : `${f.toFixed(digits)}°`;
};

const co2Color = (ppm: number | null | undefined) => {
  if (ppm == null) return 'text-zinc-500';
  if (ppm < 800) return 'text-emerald-400';
  if (ppm < 1200) return 'text-yellow-400';
  if (ppm < 2000) return 'text-orange-400';
  return 'text-red-500';
};

const modeStyle: Record<string, string> = {
  heat: 'text-orange-300 bg-orange-500/10 border-orange-500/30',
  cool: 'text-sky-300 bg-sky-500/10 border-sky-500/30',
  auto: 'text-violet-300 bg-violet-500/10 border-violet-500/30',
  off: 'text-zinc-400 bg-zinc-800/60 border-zinc-700',
};

const timeOf = (unixSeconds: number) =>
  new Date(unixSeconds * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });

const ago = (unixSeconds: number) => {
  const seconds = Math.max(0, Date.now() / 1000 - unixSeconds);
  if (seconds < 90) return `${Math.round(seconds)}s ago`;
  if (seconds < 5400) return `${Math.round(seconds / 60)}m ago`;
  return `${Math.round(seconds / 3600)}h ago`;
};

interface StepperProps {
  label: string;
  value: number;
  disabled: boolean;
  onChange: (next: number) => void;
}

const Stepper: React.FC<StepperProps> = ({ label, value, disabled, onChange }) => (
  <div className="flex items-center justify-between gap-2">
    <span className="text-[11px] font-bold uppercase tracking-wide text-zinc-500">{label}</span>
    <div className="flex items-center gap-1">
      <button
        onClick={() => onChange(value - 1)}
        disabled={disabled}
        className="w-7 h-7 rounded-md bg-zinc-800 text-zinc-300 hover:bg-zinc-700 disabled:opacity-40 text-sm font-bold"
        aria-label={`Lower ${label}`}
      >−</button>
      <span className="w-12 text-center font-mono text-sm text-zinc-200">{value}°F</span>
      <button
        onClick={() => onChange(value + 1)}
        disabled={disabled}
        className="w-7 h-7 rounded-md bg-zinc-800 text-zinc-300 hover:bg-zinc-700 disabled:opacity-40 text-sm font-bold"
        aria-label={`Raise ${label}`}
      >+</button>
    </div>
  </div>
);

interface ZoneCardProps {
  zone: HouseZone;
  sensors: HouseSensor[];
  busy: boolean;
  controlEnabled: boolean;
  onMode: (zone: HouseZone, mode: string, setpointC?: number) => void;
  onSettings: (zone: HouseZone, update: Partial<HouseZoneSettings> & { sensor_mac?: string }) => void;
  onResume: (zone: HouseZone) => void;
}

const ZoneCard: React.FC<ZoneCardProps> = ({ zone, sensors, busy, controlEnabled, onMode, onSettings, onResume }) => {
  const [showBands, setShowBands] = useState(false);
  const settings = zone.settings;
  const reading = zone.sensor?.reading ?? null;
  const roomTemp = reading?.temp_c ?? null;
  const activeSetpoint = zone.mode === 'heat' ? zone.heat_setpoint_c : zone.mode === 'cool' ? zone.cool_setpoint_c : null;
  const held = zone.manual_hold_until != null;

  const setBand = (key: keyof HouseZoneSettings, value: number) => onSettings(zone, { [key]: value });

  return (
    <div className="rounded-3xl border border-zinc-800/60 bg-zinc-900/30 p-5 flex flex-col gap-4">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="text-sm font-bold uppercase tracking-wide text-zinc-300 truncate">{zone.name}</div>
          <div className="text-[11px] text-zinc-500 mt-0.5">
            {zone.connected ? `Unit reads ${fmtF(zone.room_temp_c, 0)}F` : 'Unit offline'}
            {activeSetpoint != null && ` · set ${fmtF(activeSetpoint, 0)}F`}
          </div>
        </div>
        <span className={`text-[10px] font-black uppercase px-2 py-1 rounded-full border ${modeStyle[zone.mode] ?? modeStyle.off}`}>
          {zone.mode}
        </span>
      </div>

      <div className="flex items-end justify-between">
        <div>
          <div className="text-5xl font-black text-zinc-100 leading-none">
            {roomTemp == null ? '—' : fmtF(roomTemp)}
            {roomTemp != null && <span className="text-xl text-zinc-600 font-medium">F</span>}
          </div>
          <div className="text-[11px] text-zinc-500 mt-1">
            {zone.sensor
              ? `${zone.sensor.name}${zone.sensor.stale ? ' · offline' : reading ? ` · ${ago(reading.received_at)}` : ''}`
              : 'No monitor paired'}
          </div>
        </div>
        {reading && (
          <div className="text-right text-xs space-y-0.5">
            <div className={`font-bold ${co2Color(reading.co2_ppm)}`}>{reading.co2_ppm ?? '—'} ppm</div>
            <div className="text-zinc-400">{reading.humidity?.toFixed(0) ?? '—'}% RH</div>
            <div className="text-zinc-500">PM2.5 {reading.pm25 ?? '—'}</div>
          </div>
        )}
      </div>

      <div className="grid grid-cols-4 gap-1.5">
        {MODES.map((mode) => (
          <button
            key={mode}
            onClick={() => onMode(zone, mode)}
            disabled={busy || !zone.connected}
            className={`py-2 text-[11px] font-black uppercase rounded-lg transition-all disabled:opacity-40
              ${zone.mode === mode ? 'bg-zinc-200 text-black' : 'bg-zinc-800 text-zinc-400 hover:bg-zinc-700 hover:text-zinc-200'}`}
          >
            {mode}
          </button>
        ))}
      </div>

      {activeSetpoint != null && (
        <div className="flex items-center justify-between">
          <span className="text-[11px] font-bold uppercase tracking-wide text-zinc-500">Unit setpoint</span>
          <div className="flex items-center gap-1">
            <button
              onClick={() => onMode(zone, zone.mode, activeSetpoint - 0.5)}
              disabled={busy}
              className="w-7 h-7 rounded-md bg-zinc-800 text-zinc-300 hover:bg-zinc-700 disabled:opacity-40 text-sm font-bold"
              aria-label="Lower setpoint"
            >−</button>
            <span className="w-14 text-center font-mono text-sm text-zinc-200">{fmtF(activeSetpoint)}F</span>
            <button
              onClick={() => onMode(zone, zone.mode, activeSetpoint + 0.5)}
              disabled={busy}
              className="w-7 h-7 rounded-md bg-zinc-800 text-zinc-300 hover:bg-zinc-700 disabled:opacity-40 text-sm font-bold"
              aria-label="Raise setpoint"
            >+</button>
          </div>
        </div>
      )}

      <div className="rounded-2xl border border-zinc-800/70 bg-black/20 p-3 space-y-3">
        <div className="flex items-center justify-between gap-2">
          <select
            value={settings.sensor_mac ?? ''}
            onChange={(event) => onSettings(zone, { sensor_mac: event.target.value })}
            disabled={busy}
            className="flex-1 min-w-0 bg-zinc-900 border border-zinc-700 rounded-lg px-2 py-1.5 text-xs text-zinc-300"
            aria-label={`Monitor for ${zone.name}`}
          >
            <option value="">No monitor</option>
            {sensors.map((sensor) => (
              <option key={sensor.mac} value={sensor.mac}>
                {sensor.name}
                {sensor.reading?.temp_c != null ? ` (${fmtF(sensor.reading.temp_c)}F)` : ''}
                {sensor.zone_serial && sensor.zone_serial !== zone.serial ? ' · in use' : ''}
              </option>
            ))}
          </select>
          <button
            onClick={() => onSettings(zone, { automation_enabled: !settings.automation_enabled })}
            disabled={busy || !settings.sensor_mac}
            className={`shrink-0 px-3 py-1.5 text-[11px] font-black uppercase rounded-lg transition-all disabled:opacity-40
              ${settings.automation_enabled ? 'bg-emerald-500 text-black hover:bg-emerald-400' : 'bg-zinc-800 text-zinc-400 hover:bg-zinc-700'}`}
          >
            {settings.automation_enabled ? 'Auto on' : 'Auto off'}
          </button>
        </div>

        <div className="flex items-center justify-between gap-2 text-[11px]">
          <button onClick={() => setShowBands(!showBands)} className="text-zinc-400 hover:text-zinc-200 font-bold uppercase tracking-wide">
            Heat {settings.heat_on_temp_f}–{settings.heat_off_temp_f}°F
            {settings.cool_enabled && ` · Cool ${settings.cool_off_temp_f}–${settings.cool_on_temp_f}°F`}
            <span className="ml-1 text-zinc-600">{showBands ? '▲' : '▼'}</span>
          </button>
        </div>

        {showBands && (
          <div className="space-y-2 pt-1">
            <Stepper label="Heat on at" value={settings.heat_on_temp_f} disabled={busy}
              onChange={(value) => setBand('heat_on_temp_f', value)} />
            <Stepper label="Heat off at" value={settings.heat_off_temp_f} disabled={busy}
              onChange={(value) => setBand('heat_off_temp_f', value)} />
            <label className="flex items-center justify-between gap-2 text-[11px] font-bold uppercase tracking-wide text-zinc-500">
              Cooling
              <input
                type="checkbox"
                checked={settings.cool_enabled}
                disabled={busy}
                onChange={(event) => onSettings(zone, { cool_enabled: event.target.checked })}
                className="accent-sky-500"
              />
            </label>
            {settings.cool_enabled && (
              <>
                <Stepper label="Cool off at" value={settings.cool_off_temp_f} disabled={busy}
                  onChange={(value) => setBand('cool_off_temp_f', value)} />
                <Stepper label="Cool on at" value={settings.cool_on_temp_f} disabled={busy}
                  onChange={(value) => setBand('cool_on_temp_f', value)} />
              </>
            )}
          </div>
        )}

        {(zone.automation_status || held) && (
          <div className="flex items-center justify-between gap-2 text-[11px]">
            <span className={held ? 'text-amber-300' : 'text-zinc-500'}>
              {held ? `Held until ${timeOf(zone.manual_hold_until!)}` : zone.automation_status}
              {!controlEnabled && settings.automation_enabled && !held ? ' (dry run)' : ''}
            </span>
            {held && (
              <button
                onClick={() => onResume(zone)}
                disabled={busy}
                className="px-2 py-1 rounded-md bg-amber-500/15 text-amber-200 hover:bg-amber-500/25 font-bold uppercase disabled:opacity-40"
              >Resume</button>
            )}
          </div>
        )}
      </div>
    </div>
  );
};

const SensorRow: React.FC<{ sensor: HouseSensor; zoneName: string | null; onRename: (name: string) => void }> = ({ sensor, zoneName, onRename }) => {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(sensor.name);
  const reading = sensor.reading;
  return (
    <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2 py-3 border-b border-zinc-800/60 last:border-0">
      <div className="min-w-0">
        {editing ? (
          <form
            className="flex gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              onRename(draft);
              setEditing(false);
            }}
          >
            <input
              value={draft}
              onChange={(event) => setDraft(event.target.value)}
              maxLength={40}
              autoFocus
              className="bg-zinc-900 border border-zinc-700 rounded-lg px-2 py-1 text-sm text-zinc-200"
            />
            <button type="submit" className="text-xs font-bold uppercase text-emerald-400">Save</button>
            <button type="button" onClick={() => setEditing(false)} className="text-xs font-bold uppercase text-zinc-500">Cancel</button>
          </form>
        ) : (
          <button onClick={() => { setDraft(sensor.name); setEditing(true); }} className="text-sm font-bold text-zinc-300 hover:text-white text-left">
            {sensor.name} <span className="text-zinc-600 text-xs">✎</span>
          </button>
        )}
        <div className="text-[11px] text-zinc-500 mt-0.5">
          {zoneName ? `Drives ${zoneName}` : 'Not paired'} · …{sensor.mac.slice(-4)}
          {reading?.battery != null && ` · 🔋 ${reading.battery}%`}
        </div>
      </div>
      <div className="flex items-center gap-4 text-sm">
        {sensor.stale ? (
          <span className="text-xs font-bold uppercase text-rose-400">{reading ? `Offline · ${ago(reading.received_at)}` : 'No data yet'}</span>
        ) : (
          <>
            <span className="font-bold text-zinc-200">{fmtF(reading?.temp_c)}F</span>
            <span className="text-zinc-400">{reading?.humidity?.toFixed(0) ?? '—'}%</span>
            <span className={`font-bold ${co2Color(reading?.co2_ppm)}`}>{reading?.co2_ppm ?? '—'} ppm</span>
          </>
        )}
      </div>
    </div>
  );
};

const UNLOCK_CONFIRM_MS = 5_000;

const LockCard: React.FC<{ lock: HouseLock; onCommand: (action: 'lock' | 'unlock') => Promise<void> }> = ({ lock, onCommand }) => {
  const [busy, setBusy] = useState(false);
  const [confirmUnlock, setConfirmUnlock] = useState(false);

  useEffect(() => {
    if (!confirmUnlock) return undefined;
    const timer = setTimeout(() => setConfirmUnlock(false), UNLOCK_CONFIRM_MS);
    return () => clearTimeout(timer);
  }, [confirmUnlock]);

  const send = async (action: 'lock' | 'unlock') => {
    setBusy(true);
    setConfirmUnlock(false);
    try {
      await onCommand(action);
    } finally {
      setBusy(false);
    }
  };

  const known = lock.locked != null;
  const stateLabel = !known ? 'Unknown' : lock.locked ? 'Locked' : 'Unlocked';
  const stateColor = !known ? 'text-zinc-400' : lock.locked ? 'text-emerald-400' : 'text-amber-300';
  const lowBattery = lock.battery_percent != null && lock.battery_percent <= 25;

  return (
    <section className="bg-zinc-900/30 border border-zinc-800/50 rounded-3xl p-6 flex flex-col gap-4">
      <div className="flex justify-between items-start gap-3">
        <div>
          <h2 className="text-xs font-bold uppercase tracking-widest text-zinc-500">{lock.name ?? 'Front door'}</h2>
          <div className={`text-4xl font-black tracking-tight mt-1 ${stateColor}`}>{stateLabel}</div>
          <div className="text-xs text-zinc-500 mt-1">
            {lock.state_changed_at ? `since ${timeOf(lock.state_changed_at)}` : ''}
            {lock.online === false && ' · lock offline'}
            {lock.updated_at ? ` · checked ${ago(lock.updated_at)}` : ''}
          </div>
        </div>
        {lock.battery_percent != null && (
          <span className={`text-xs font-bold ${lowBattery ? 'text-rose-400' : 'text-zinc-400'}`}>
            🔋 {lock.battery_percent}%{lowBattery ? ' · replace soon' : ''}
          </span>
        )}
      </div>
      {lock.error && <div className="text-xs text-amber-300">Philips: {lock.error}</div>}
      <div className="flex gap-2">
        <button
          disabled={busy || lock.locked === true}
          onClick={() => send('lock')}
          className="flex-1 rounded-xl py-3 text-sm font-bold uppercase tracking-wide bg-zinc-800 text-zinc-200 disabled:opacity-40 hover:bg-zinc-700"
        >
          Lock
        </button>
        {lock.allow_unlock && (
          <button
            disabled={busy || lock.locked === false}
            onClick={() => (confirmUnlock ? send('unlock') : setConfirmUnlock(true))}
            className={`flex-1 rounded-xl py-3 text-sm font-bold uppercase tracking-wide disabled:opacity-40
              ${confirmUnlock ? 'bg-amber-500 text-zinc-950' : 'bg-zinc-800 text-zinc-200 hover:bg-zinc-700'}`}
          >
            {confirmUnlock ? 'Tap again to unlock' : 'Unlock'}
          </button>
        )}
      </div>
    </section>
  );
};

const HomeDashboard: React.FC = () => {
  const [snapshot, setSnapshot] = useState<HouseSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busyZone, setBusyZone] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setSnapshot(await fetchHouse());
      setError(null);
    } catch (loadError) {
      setError(loadError instanceof Error ? loadError.message : String(loadError));
    }
  }, []);

  useEffect(() => {
    load();
    const timer = setInterval(load, POLL_MS);
    return () => clearInterval(timer);
  }, [load]);

  const run = async (zone: HouseZone, action: () => Promise<unknown>) => {
    setBusyZone(zone.serial);
    try {
      await action();
      setError(null);
    } catch (actionError) {
      setError(`${zone.name}: ${actionError instanceof Error ? actionError.message : String(actionError)}`);
    } finally {
      setBusyZone(null);
      load();
    }
  };

  if (!snapshot) {
    return (
      <div className="text-zinc-500 text-sm py-12 text-center">
        {error ? `Home is unavailable: ${error}` : 'Loading home…'}
      </div>
    );
  }

  const zoneNames = new Map(snapshot.zones.map((zone) => [zone.serial, zone.name]));

  return (
    <div className="flex flex-col gap-6">
      {error && (
        <div className="rounded-2xl border border-rose-500/50 bg-rose-950/40 p-4 text-sm text-rose-200">{error}</div>
      )}
      {snapshot.kumo_error && (
        <div className="rounded-2xl border border-amber-400/40 bg-amber-950/30 p-4 text-sm text-amber-200">
          Kumo: {snapshot.kumo_error}
        </div>
      )}
      {!snapshot.active_control_enabled && (
        <div className="rounded-2xl border border-zinc-700 bg-zinc-900/50 p-4 text-xs text-zinc-400">
          Home automation is in dry-run: zones show what they would do, but only manual changes are sent.
        </div>
      )}

      {snapshot.lock && (
        <LockCard
          lock={snapshot.lock}
          onCommand={async (action) => {
            try {
              await setHouseDoorLock(action);
              setError(null);
            } catch (lockError) {
              setError(`Front door: ${lockError instanceof Error ? lockError.message : String(lockError)}`);
            } finally {
              load();
            }
          }}
        />
      )}

      <section className="grid grid-cols-1 md:grid-cols-2 gap-4">
        {snapshot.zones.map((zone) => (
          <ZoneCard
            key={zone.serial}
            zone={zone}
            sensors={snapshot.sensors}
            busy={busyZone === zone.serial}
            controlEnabled={snapshot.active_control_enabled}
            onMode={(target, mode, setpointC) => run(target, () => setHouseZoneMode(target.serial, mode, setpointC))}
            onSettings={(target, update) => run(target, () => updateHouseZoneSettings(target.serial, update))}
            onResume={(target) => run(target, () => resumeHouseZone(target.serial))}
          />
        ))}
        {snapshot.zones.length === 0 && (
          <div className="text-zinc-500 text-sm">No zones yet. The first Kumo read happens within a minute of startup.</div>
        )}
      </section>

      <section className="bg-zinc-900/30 border border-zinc-800/50 rounded-3xl p-6">
        <h2 className="text-xs font-bold uppercase tracking-widest text-zinc-500 mb-2">Air monitors</h2>
        {snapshot.sensors.map((sensor) => (
          <SensorRow
            key={sensor.mac}
            sensor={sensor}
            zoneName={sensor.zone_serial ? zoneNames.get(sensor.zone_serial) ?? null : null}
            onRename={async (name) => {
              try {
                await renameHouseSensor(sensor.mac, name);
              } catch (renameError) {
                setError(renameError instanceof Error ? renameError.message : String(renameError));
              }
              load();
            }}
          />
        ))}
      </section>

      {snapshot.recent_actions.length > 0 && (
        <section className="bg-zinc-900/30 border border-zinc-800/50 rounded-3xl p-6">
          <h2 className="text-xs font-bold uppercase tracking-widest text-zinc-500 mb-3">Recent changes</h2>
          <div className="space-y-1.5">
            {snapshot.recent_actions.slice(0, 12).map((action, index) => (
              <div key={`${action.timestamp}-${index}`} className="flex justify-between gap-3 text-xs">
                <span className="text-zinc-300">
                  <span className="font-bold">{action.zone_name}</span> → {action.action}
                  {action.setpoint_c != null && ` ${fmtF(action.setpoint_c, 0)}F`}
                  <span className="text-zinc-500"> · {action.source}{action.reason ? `: ${action.reason}` : ''}</span>
                </span>
                <span className="text-zinc-600 font-mono shrink-0">{action.timestamp.slice(5, 16)}</span>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
};

export default HomeDashboard;

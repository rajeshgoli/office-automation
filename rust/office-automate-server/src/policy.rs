use std::collections::VecDeque;

use crate::{config::ThresholdsConfig, state::OccupancyState, status::TemperatureBands};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VentilationSpeed {
    Off,
    Quiet,
    Medium,
    Turbo,
}

impl VentilationSpeed {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Quiet => "quiet",
            Self::Medium => "medium",
            Self::Turbo => "turbo",
        }
    }

    fn priority(self) -> i8 {
        match self {
            Self::Off => 0,
            Self::Quiet => 1,
            Self::Medium => 2,
            Self::Turbo => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HvacBandAction {
    PauseHeat,
    StartHeat,
    StartCool,
    StopCool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HvacMode {
    Off,
    Heat,
    Cool,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ErvPolicyInput {
    pub occupancy: OccupancyState,
    pub door_open: bool,
    pub door_open_seconds: Option<f64>,
    pub door_closed_seconds: Option<f64>,
    pub window_open: bool,
    pub co2_ppm: Option<i64>,
    pub tvoc: Option<i64>,
    pub current_status_known: bool,
    pub current_running: bool,
    pub current_speed: VentilationSpeed,
    pub current_negative_pressure: Option<bool>,
    pub target_negative_pressure: bool,
    pub manual_override: Option<VentilationSpeed>,
    pub last_speed_changed_at: Option<f64>,
    pub bypass_dwell: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErvDecision {
    NoChange,
    SuppressedByDwell {
        target_speed: VentilationSpeed,
        reason: String,
    },
    SetSpeed {
        target_speed: VentilationSpeed,
        reason: String,
        bypass_dwell: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AirQualityReading {
    pub co2_ppm: Option<i64>,
    pub tvoc: Option<i64>,
    pub temp_c: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    at: f64,
    value: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ErvPolicyState {
    co2_history: VecDeque<Sample>,
    tvoc_history: VecDeque<Sample>,
    pub plateau_detected: bool,
    pub outdoor_co2_baseline: Option<i64>,
    pub tvoc_away_ventilation_active: bool,
    pub tvoc_baseline: Option<i64>,
    pub tvoc_plateau_detected: bool,
    pub away_start_at: Option<f64>,
    pub room_closed_since: Option<f64>,
    pub room_closed_state_known: bool,
    pub away_stale_flush_active_until: Option<f64>,
    pub away_stale_flush_next_due_at: Option<f64>,
}

impl ErvPolicyState {
    pub fn new(thresholds: &ThresholdsConfig) -> Self {
        Self {
            co2_history: VecDeque::with_capacity(thresholds.co2_history_size),
            tvoc_history: VecDeque::with_capacity(thresholds.tvoc_away_history_size),
            plateau_detected: false,
            outdoor_co2_baseline: None,
            tvoc_away_ventilation_active: false,
            tvoc_baseline: None,
            tvoc_plateau_detected: false,
            away_start_at: None,
            room_closed_since: None,
            room_closed_state_known: false,
            away_stale_flush_active_until: None,
            away_stale_flush_next_due_at: None,
        }
    }

    pub fn record_reading(
        &mut self,
        thresholds: &ThresholdsConfig,
        now: f64,
        reading: AirQualityReading,
    ) {
        if let Some(co2_ppm) = reading.co2_ppm {
            push_bounded(
                &mut self.co2_history,
                thresholds.co2_history_size,
                Sample {
                    at: now,
                    value: co2_ppm,
                },
            );
        }

        if let Some(tvoc) = reading.tvoc {
            push_bounded(
                &mut self.tvoc_history,
                thresholds.tvoc_away_history_size,
                Sample {
                    at: now,
                    value: tvoc,
                },
            );
        }
    }

    #[cfg(test)]
    pub(crate) fn air_quality_sample_counts(&self) -> (usize, usize) {
        (self.co2_history.len(), self.tvoc_history.len())
    }

    pub fn on_occupancy_transition(
        &mut self,
        thresholds: &ThresholdsConfig,
        old_state: OccupancyState,
        new_state: OccupancyState,
        now: f64,
        door_open: bool,
        window_open: bool,
    ) {
        if old_state == new_state {
            return;
        }

        if new_state == OccupancyState::Away {
            self.co2_history.clear();
            self.tvoc_history.clear();
            self.plateau_detected = false;
            self.outdoor_co2_baseline = None;
            self.away_start_at = Some(now);
            self.away_stale_flush_active_until = None;
            self.away_stale_flush_next_due_at = None;
            self.update_room_closed_tracking(now, door_open, window_open, false);
            if thresholds.away_stale_flush_enabled && self.room_closed_since.is_some() {
                let interval = (thresholds.away_stale_flush_interval_hours.max(1) * 3600) as f64;
                let first_due = self.room_closed_since.expect("room closed since set") + interval;
                self.away_stale_flush_next_due_at =
                    Some(if now >= first_due { now } else { first_due });
            }
        }

        if new_state == OccupancyState::Present {
            self.away_start_at = None;
            self.away_stale_flush_active_until = None;
            self.away_stale_flush_next_due_at = None;
            self.tvoc_away_ventilation_active = false;
            self.tvoc_plateau_detected = false;
            self.plateau_detected = false;
            self.outdoor_co2_baseline = None;
        }
    }

    pub fn update_room_closed_tracking(
        &mut self,
        now: f64,
        door_open: bool,
        window_open: bool,
        mark_state_known: bool,
    ) {
        if mark_state_known {
            self.room_closed_state_known = true;
        }

        if !self.room_closed_state_known {
            return;
        }

        if !door_open && !window_open {
            if self.room_closed_since.is_none() {
                self.room_closed_since = Some(now);
            }
            return;
        }

        self.room_closed_since = None;
        self.away_stale_flush_active_until = None;
        self.away_stale_flush_next_due_at = None;
    }

    pub fn decide_erv(
        &mut self,
        thresholds: &ThresholdsConfig,
        input: ErvPolicyInput,
        now: f64,
    ) -> ErvDecision {
        if input.window_open {
            self.tvoc_away_ventilation_active = false;
            if input.current_running {
                return target_decision(
                    thresholds,
                    &input,
                    now,
                    VentilationSpeed::Off,
                    "safety_interlock".to_string(),
                    true,
                );
            }
            return ErvDecision::NoChange;
        }

        if input.door_open {
            self.tvoc_away_ventilation_active = false;
            if input.current_running && door_open_safety_delay_elapsed(thresholds, &input) {
                return target_decision(
                    thresholds,
                    &input,
                    now,
                    VentilationSpeed::Off,
                    "safety_interlock".to_string(),
                    true,
                );
            }
            return ErvDecision::NoChange;
        }

        if let Some(target_speed) = input.manual_override {
            return target_decision(
                thresholds,
                &input,
                now,
                target_speed,
                "manual_override".to_string(),
                true,
            );
        }

        let co2_critical_on = input
            .co2_ppm
            .is_some_and(|co2| co2 >= thresholds.co2_critical_ppm);
        let co2_critical_off = input.co2_ppm.is_some_and(|co2| {
            co2 < thresholds.co2_critical_ppm - thresholds.co2_critical_hysteresis_ppm
        });
        let co2_needs_refresh = input
            .co2_ppm
            .is_some_and(|co2| co2 > thresholds.co2_refresh_target_ppm);
        let tvoc_needs_clearing = input
            .tvoc
            .is_some_and(|tvoc| tvoc > thresholds.tvoc_away_threshold);
        let post_renovation_active = thresholds.post_renovation_active_at(now);
        let post_renovation_tvoc_needs_clearing = post_renovation_active
            && input
                .tvoc
                .is_some_and(|tvoc| tvoc > thresholds.post_renovation_tvoc_threshold);
        let tvoc_at_target = input.tvoc.is_some_and(|tvoc| {
            tvoc <= if post_renovation_active {
                match input.occupancy {
                    OccupancyState::Present => thresholds.post_renovation_present_tvoc_target,
                    OccupancyState::Away => thresholds.post_renovation_away_tvoc_target,
                }
            } else {
                thresholds.tvoc_away_target
            }
        });
        let air_quality_available = input.co2_ppm.is_some() || input.tvoc.is_some();

        match input.occupancy {
            OccupancyState::Present => {
                if co2_critical_on {
                    return target_decision(
                        thresholds,
                        &input,
                        now,
                        VentilationSpeed::Quiet,
                        format!(
                            "present_co2_critical_{}ppm",
                            input.co2_ppm.expect("co2 critical checked")
                        ),
                        true,
                    );
                }

                if post_renovation_active {
                    if post_renovation_tvoc_needs_clearing {
                        return target_decision(
                            thresholds,
                            &input,
                            now,
                            VentilationSpeed::Quiet,
                            format!(
                                "post_renovation_present_tVOC={}",
                                input.tvoc.expect("post-renovation tVOC checked")
                            ),
                            true,
                        );
                    }

                    if let Some(tvoc) = input.tvoc {
                        if tvoc <= thresholds.post_renovation_present_tvoc_target {
                            return target_decision(
                                thresholds,
                                &input,
                                now,
                                VentilationSpeed::Off,
                                format!("post_renovation_present_tVOC_target={tvoc}"),
                                input.bypass_dwell,
                            );
                        }

                        if input.current_running {
                            return target_decision(
                                thresholds,
                                &input,
                                now,
                                VentilationSpeed::Quiet,
                                format!("post_renovation_present_tVOC={tvoc}"),
                                input.bypass_dwell,
                            );
                        }

                        return ErvDecision::NoChange;
                    }
                } else if input.current_running && input.current_speed == VentilationSpeed::Quiet {
                    if co2_critical_off {
                        return target_decision(
                            thresholds,
                            &input,
                            now,
                            VentilationSpeed::Off,
                            format!(
                                "present_co2_hysteresis_{}ppm",
                                input.co2_ppm.expect("co2 off checked")
                            ),
                            input.bypass_dwell,
                        );
                    }
                    return ErvDecision::NoChange;
                }

                if input.current_running && air_quality_available {
                    return target_decision(
                        thresholds,
                        &input,
                        now,
                        VentilationSpeed::Off,
                        "present_air_quality_ok".to_string(),
                        input.bypass_dwell,
                    );
                }

                ErvDecision::NoChange
            }
            OccupancyState::Away => {
                if door_close_entry_grace_active(thresholds, &input) {
                    return ErvDecision::NoChange;
                }

                if self.initial_away_settle_active(thresholds, now) {
                    return ErvDecision::NoChange;
                }

                let stale_speed = self.away_stale_flush_speed_if_active(
                    thresholds,
                    now,
                    input.door_open,
                    input.window_open,
                );
                let mut co2_speed = None;
                let mut co2_fallback_turbo = false;
                let mut tvoc_speed = None;
                let latest_tvoc = input.tvoc.or_else(|| self.latest_tvoc());

                if co2_needs_refresh {
                    co2_speed =
                        self.adaptive_co2_speed(thresholds, input.co2_ppm.expect("co2"), now);
                    if co2_speed.is_none() {
                        co2_speed = Some(VentilationSpeed::Turbo);
                        co2_fallback_turbo = true;
                    }
                }

                if tvoc_needs_clearing
                    || post_renovation_tvoc_needs_clearing
                    || self.tvoc_away_ventilation_active
                {
                    if tvoc_at_target && self.tvoc_away_ventilation_active {
                        self.tvoc_away_ventilation_active = false;
                        self.tvoc_plateau_detected = false;
                    } else if let Some(tvoc) = latest_tvoc {
                        tvoc_speed = self.adaptive_tvoc_speed(thresholds, tvoc, now);
                        if !self.tvoc_away_ventilation_active
                            && (tvoc_needs_clearing || post_renovation_tvoc_needs_clearing)
                        {
                            self.tvoc_away_ventilation_active = true;
                        }
                    }
                }

                if stale_speed.is_none()
                    && co2_speed == Some(VentilationSpeed::Off)
                    && (tvoc_speed == Some(VentilationSpeed::Off)
                        || !self.tvoc_away_ventilation_active)
                {
                    if post_renovation_active {
                        return target_decision(
                            thresholds,
                            &input,
                            now,
                            post_renovation_min_speed(thresholds),
                            "post_renovation_minimum_ventilation".to_string(),
                            input.bypass_dwell,
                        );
                    }
                    if input.current_running {
                        let reason = if self.plateau_detected {
                            "co2_plateau"
                        } else {
                            "targets_reached"
                        };
                        return target_decision(
                            thresholds,
                            &input,
                            now,
                            VentilationSpeed::Off,
                            reason.to_string(),
                            input.bypass_dwell,
                        );
                    }
                    return ErvDecision::NoChange;
                }

                let selected = select_away_candidate(co2_speed, tvoc_speed, stale_speed);
                if let Some((source, target_speed)) = selected {
                    if target_speed == VentilationSpeed::Off {
                        if post_renovation_active {
                            return target_decision(
                                thresholds,
                                &input,
                                now,
                                post_renovation_min_speed(thresholds),
                                "post_renovation_minimum_ventilation".to_string(),
                                input.bypass_dwell,
                            );
                        }
                        return ErvDecision::NoChange;
                    }

                    let reason = match source {
                        AwaySource::Co2 => {
                            let co2 = input.co2_ppm.expect("co2 source selected");
                            if co2_fallback_turbo {
                                format!("away_refresh_CO2={co2}ppm")
                            } else {
                                format!("away_adaptive_{}_CO2={co2}ppm", target_speed.as_str())
                            }
                        }
                        AwaySource::Tvoc => {
                            let tvoc = latest_tvoc.expect("tVOC source selected");
                            format!("away_adaptive_{}_tVOC={tvoc}", target_speed.as_str())
                        }
                        AwaySource::Stale => {
                            format!("away_stale_flush_{}", target_speed.as_str())
                        }
                    };
                    let bypass = input.bypass_dwell
                        || (source == AwaySource::Co2
                            && target_speed == VentilationSpeed::Turbo
                            && self.initial_away_turbo_active(thresholds, now));

                    return target_decision(thresholds, &input, now, target_speed, reason, bypass);
                }

                if !co2_needs_refresh
                    && !self.tvoc_away_ventilation_active
                    && stale_speed.is_none()
                    && input.current_running
                    && air_quality_available
                {
                    if post_renovation_active {
                        return target_decision(
                            thresholds,
                            &input,
                            now,
                            post_renovation_min_speed(thresholds),
                            "post_renovation_minimum_ventilation".to_string(),
                            input.bypass_dwell,
                        );
                    }
                    return target_decision(
                        thresholds,
                        &input,
                        now,
                        VentilationSpeed::Off,
                        "air_quality_ok".to_string(),
                        input.bypass_dwell,
                    );
                }

                if co2_needs_refresh || tvoc_needs_clearing || post_renovation_tvoc_needs_clearing {
                    let trigger = if co2_needs_refresh {
                        format!("CO2={}ppm", input.co2_ppm.expect("co2 trigger"))
                    } else {
                        format!("tVOC={}", input.tvoc.expect("tVOC trigger"))
                    };
                    return target_decision(
                        thresholds,
                        &input,
                        now,
                        VentilationSpeed::Turbo,
                        format!("away_refresh_{trigger}"),
                        input.bypass_dwell || self.initial_away_turbo_active(thresholds, now),
                    );
                }

                if post_renovation_active {
                    return target_decision(
                        thresholds,
                        &input,
                        now,
                        post_renovation_min_speed(thresholds),
                        "post_renovation_minimum_ventilation".to_string(),
                        input.bypass_dwell,
                    );
                }

                ErvDecision::NoChange
            }
        }
    }

    fn co2_rate_of_change(&self) -> Option<f64> {
        rate_of_change(&self.co2_history)
    }

    fn tvoc_rate_of_change(&self) -> Option<f64> {
        rate_of_change(&self.tvoc_history)
    }

    fn latest_tvoc(&self) -> Option<i64> {
        self.tvoc_history.back().map(|sample| sample.value)
    }

    fn detect_co2_plateau(&mut self, thresholds: &ThresholdsConfig) -> bool {
        if !thresholds.co2_plateau_enabled {
            return false;
        }

        let current_co2 = self.co2_history.back().map(|sample| sample.value);
        if self.plateau_detected && self.outdoor_co2_baseline.is_none() {
            self.plateau_detected = false;
        }

        if self.plateau_detected {
            if let (Some(current), Some(baseline)) = (current_co2, self.outdoor_co2_baseline) {
                if current < baseline + thresholds.co2_plateau_release_delta_ppm {
                    return true;
                }
                self.plateau_detected = false;
                self.outdoor_co2_baseline = None;
            } else {
                return true;
            }
        }

        let min_readings = 20.max((thresholds.co2_plateau_window_minutes * 2) as usize);
        if self.co2_history.len() < min_readings {
            return false;
        }

        let current_co2 = current_co2.expect("history has readings");
        if current_co2 > thresholds.co2_plateau_min_co2 {
            return false;
        }

        let Some(rate) = self.co2_rate_of_change() else {
            return false;
        };

        if rate.abs() < thresholds.co2_plateau_rate_threshold {
            self.outdoor_co2_baseline = Some(current_co2);
            self.plateau_detected = true;
            return true;
        }

        false
    }

    fn adaptive_co2_speed(
        &mut self,
        thresholds: &ThresholdsConfig,
        _co2: i64,
        now: f64,
    ) -> Option<VentilationSpeed> {
        if !thresholds.co2_adaptive_speed_enabled {
            return None;
        }

        if self.detect_co2_plateau(thresholds) {
            return Some(VentilationSpeed::Off);
        }

        if self.initial_away_turbo_active(thresholds, now) {
            return Some(VentilationSpeed::Turbo);
        }

        let rate = self.co2_rate_of_change()?;
        let abs_rate = rate.abs();
        if abs_rate > thresholds.co2_rate_turbo_threshold {
            Some(VentilationSpeed::Turbo)
        } else if abs_rate > thresholds.co2_rate_medium_threshold {
            Some(VentilationSpeed::Medium)
        } else if abs_rate > thresholds.co2_rate_quiet_threshold {
            Some(VentilationSpeed::Quiet)
        } else {
            Some(VentilationSpeed::Quiet)
        }
    }

    fn detect_tvoc_plateau(&mut self, thresholds: &ThresholdsConfig) -> bool {
        if !thresholds.tvoc_away_enabled || self.tvoc_history.len() < 20 {
            return false;
        }

        let current_tvoc = self
            .tvoc_history
            .back()
            .expect("history has readings")
            .value;
        if current_tvoc > thresholds.tvoc_away_target + 20 {
            return false;
        }

        let Some(rate) = self.tvoc_rate_of_change() else {
            return false;
        };
        if rate.abs() < thresholds.tvoc_plateau_rate_threshold {
            self.tvoc_baseline = Some(current_tvoc);
            return true;
        }

        false
    }

    fn adaptive_tvoc_speed(
        &mut self,
        thresholds: &ThresholdsConfig,
        _tvoc: i64,
        now: f64,
    ) -> Option<VentilationSpeed> {
        if !thresholds.tvoc_away_enabled {
            return None;
        }

        if self.initial_away_turbo_active(thresholds, now) {
            return Some(VentilationSpeed::Turbo);
        }

        if self.detect_tvoc_plateau(thresholds) {
            self.tvoc_plateau_detected = true;
            if thresholds.post_renovation_active_at(now) {
                return Some(VentilationSpeed::Quiet);
            }
            return Some(VentilationSpeed::Off);
        }

        let rate = self.tvoc_rate_of_change()?;
        let abs_rate = rate.abs();
        if abs_rate > thresholds.tvoc_rate_turbo_threshold {
            Some(VentilationSpeed::Turbo)
        } else if abs_rate > thresholds.tvoc_rate_medium_threshold {
            Some(VentilationSpeed::Medium)
        } else if abs_rate > thresholds.tvoc_rate_quiet_threshold {
            Some(VentilationSpeed::Quiet)
        } else {
            Some(VentilationSpeed::Quiet)
        }
    }

    fn away_stale_flush_speed_if_active(
        &mut self,
        thresholds: &ThresholdsConfig,
        now: f64,
        door_open: bool,
        window_open: bool,
    ) -> Option<VentilationSpeed> {
        if !thresholds.away_stale_flush_enabled {
            self.away_stale_flush_active_until = None;
            self.away_stale_flush_next_due_at = None;
            return None;
        }

        self.update_room_closed_tracking(now, door_open, window_open, false);
        self.room_closed_since?;

        let interval = (thresholds.away_stale_flush_interval_hours.max(1) * 3600) as f64;
        let duration = (thresholds.away_stale_flush_duration_minutes.max(1) * 60) as f64;

        if self.away_stale_flush_next_due_at.is_none() {
            let first_due = self.room_closed_since.expect("room closed") + interval;
            self.away_stale_flush_next_due_at =
                Some(if now >= first_due { now } else { first_due });
        }

        if self
            .away_stale_flush_active_until
            .is_some_and(|active_until| now >= active_until)
        {
            self.away_stale_flush_active_until = None;
        }

        if self.away_stale_flush_active_until.is_none()
            && self
                .away_stale_flush_next_due_at
                .is_some_and(|next_due| now >= next_due)
        {
            self.away_stale_flush_active_until = Some(now + duration);
            self.away_stale_flush_next_due_at = Some(now + interval);
        }

        if self
            .away_stale_flush_active_until
            .is_some_and(|active_until| now < active_until)
        {
            return Some(stale_flush_speed(thresholds));
        }

        None
    }

    fn initial_away_settle_active(&self, thresholds: &ThresholdsConfig, now: f64) -> bool {
        thresholds.min_away_seconds_before_erv > 0
            && self.away_start_at.is_some_and(|started_at| {
                now - started_at < thresholds.min_away_seconds_before_erv as f64
            })
    }

    fn initial_away_turbo_active(&self, thresholds: &ThresholdsConfig, now: f64) -> bool {
        self.away_start_at.is_some_and(|started_at| {
            (now - started_at) / 60.0 < thresholds.co2_turbo_duration_minutes as f64
        })
    }
}

/// Decide the next HVAC band step. The heat band depends on occupancy: the
/// normal band while PRESENT, the away (setback) band while AWAY, at any hour.
pub fn get_hvac_band_action(
    temp_f: Option<f64>,
    hvac_mode: HvacMode,
    state: OccupancyState,
    erv_running: bool,
    min_temp_f: f64,
    bands: &TemperatureBands,
) -> Option<HvacBandAction> {
    let temp_f = temp_f?;
    let (heat_on_temp_f, heat_off_temp_f) = match state {
        OccupancyState::Present => (bands.heat_on_temp_f as f64, bands.heat_off_temp_f as f64),
        OccupancyState::Away => (
            bands.away_heat_on_temp_f as f64,
            bands.away_heat_off_temp_f as f64,
        ),
    };

    if hvac_mode == HvacMode::Heat && temp_f >= heat_off_temp_f {
        return Some(HvacBandAction::PauseHeat);
    }

    if hvac_mode == HvacMode::Cool && temp_f <= bands.cool_off_temp_f as f64 {
        return Some(HvacBandAction::StopCool);
    }

    if hvac_mode != HvacMode::Off {
        return None;
    }

    if temp_f <= heat_on_temp_f {
        if state == OccupancyState::Away && erv_running && temp_f > min_temp_f {
            return None;
        }
        return Some(HvacBandAction::StartHeat);
    }

    if state == OccupancyState::Present && temp_f > bands.cool_on_temp_f as f64 {
        return Some(HvacBandAction::StartCool);
    }

    None
}

fn target_decision(
    thresholds: &ThresholdsConfig,
    input: &ErvPolicyInput,
    now: f64,
    target_speed: VentilationSpeed,
    reason: String,
    bypass_dwell: bool,
) -> ErvDecision {
    if target_speed == VentilationSpeed::Off && input.current_status_known && !input.current_running
    {
        return ErvDecision::NoChange;
    }
    if target_speed != VentilationSpeed::Off
        && input.current_running
        && input.current_speed == target_speed
        && input.current_negative_pressure == Some(input.target_negative_pressure)
    {
        return ErvDecision::NoChange;
    }

    if !bypass_dwell
        && thresholds.erv_min_dwell_seconds > 0
        && input
            .last_speed_changed_at
            .is_some_and(|changed_at| now - changed_at < thresholds.erv_min_dwell_seconds as f64)
    {
        return ErvDecision::SuppressedByDwell {
            target_speed,
            reason,
        };
    }

    ErvDecision::SetSpeed {
        target_speed,
        reason,
        bypass_dwell,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AwaySource {
    Co2,
    Tvoc,
    Stale,
}

fn select_away_candidate(
    co2_speed: Option<VentilationSpeed>,
    tvoc_speed: Option<VentilationSpeed>,
    stale_speed: Option<VentilationSpeed>,
) -> Option<(AwaySource, VentilationSpeed)> {
    [
        (AwaySource::Co2, co2_speed, 3_i8),
        (AwaySource::Tvoc, tvoc_speed, 2_i8),
        (AwaySource::Stale, stale_speed, 1_i8),
    ]
    .into_iter()
    .filter_map(|(source, speed, source_priority)| {
        speed.map(|speed| (source, speed, speed.priority(), source_priority))
    })
    .max_by_key(|(_, _, speed_priority, source_priority)| (*speed_priority, *source_priority))
    .map(|(source, speed, _, _)| (source, speed))
}

fn push_bounded(queue: &mut VecDeque<Sample>, max_len: usize, sample: Sample) {
    let max_len = max_len.max(1);
    if queue.len() >= max_len {
        queue.pop_front();
    }
    queue.push_back(sample);
}

fn rate_of_change(queue: &VecDeque<Sample>) -> Option<f64> {
    let oldest = queue.front()?;
    let newest = queue.back()?;
    let minutes = (newest.at - oldest.at) / 60.0;
    if minutes == 0.0 {
        return None;
    }
    Some((newest.value - oldest.value) as f64 / minutes)
}

fn stale_flush_speed(thresholds: &ThresholdsConfig) -> VentilationSpeed {
    match thresholds
        .away_stale_flush_speed
        .to_ascii_lowercase()
        .as_str()
    {
        "quiet" => VentilationSpeed::Quiet,
        "turbo" => VentilationSpeed::Turbo,
        _ => VentilationSpeed::Medium,
    }
}

fn post_renovation_min_speed(thresholds: &ThresholdsConfig) -> VentilationSpeed {
    match thresholds
        .post_renovation_min_speed
        .to_ascii_lowercase()
        .as_str()
    {
        "medium" => VentilationSpeed::Medium,
        "turbo" => VentilationSpeed::Turbo,
        _ => VentilationSpeed::Quiet,
    }
}

fn door_open_safety_delay_elapsed(thresholds: &ThresholdsConfig, input: &ErvPolicyInput) -> bool {
    thresholds.erv_door_open_grace_seconds == 0
        || input
            .door_open_seconds
            .is_some_and(|seconds| seconds >= thresholds.erv_door_open_grace_seconds as f64)
}

fn door_close_entry_grace_active(thresholds: &ThresholdsConfig, input: &ErvPolicyInput) -> bool {
    thresholds.erv_door_close_grace_seconds > 0
        && input
            .door_closed_seconds
            .is_some_and(|seconds| seconds < thresholds.erv_door_close_grace_seconds as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn away_input(co2_ppm: Option<i64>, tvoc: Option<i64>) -> ErvPolicyInput {
        ErvPolicyInput {
            occupancy: OccupancyState::Away,
            door_open: false,
            door_open_seconds: None,
            door_closed_seconds: None,
            window_open: false,
            co2_ppm,
            tvoc,
            current_status_known: true,
            current_running: false,
            current_speed: VentilationSpeed::Off,
            current_negative_pressure: Some(false),
            target_negative_pressure: false,
            manual_override: None,
            last_speed_changed_at: None,
            bypass_dwell: false,
        }
    }

    fn post_renovation_thresholds() -> ThresholdsConfig {
        ThresholdsConfig {
            post_renovation_enabled: true,
            post_renovation_expires_at: Some("2099-01-01T00:00:00-07:00".to_string()),
            post_renovation_tvoc_threshold: 150,
            post_renovation_present_tvoc_target: 120,
            post_renovation_away_tvoc_target: 40,
            post_renovation_min_speed: "quiet".to_string(),
            post_renovation_negative_pressure: true,
            min_away_seconds_before_erv: 0,
            away_stale_flush_enabled: false,
            ..ThresholdsConfig::default()
        }
    }

    #[test]
    fn window_safety_interlock_turns_running_erv_off_with_dwell_bypass() {
        let thresholds = ThresholdsConfig::default();
        let mut policy = ErvPolicyState::new(&thresholds);
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                window_open: true,
                current_running: true,
                current_speed: VentilationSpeed::Quiet,
                last_speed_changed_at: Some(1_000.0),
                ..away_input(Some(700), None)
            },
            1_001.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Off,
                reason: "safety_interlock".to_string(),
                bypass_dwell: true,
            }
        );
    }

    #[test]
    fn brief_door_open_does_not_stop_running_erv() {
        let thresholds = ThresholdsConfig {
            erv_door_open_grace_seconds: 180,
            ..ThresholdsConfig::default()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                door_open: true,
                door_open_seconds: Some(10.0),
                current_running: true,
                current_speed: VentilationSpeed::Turbo,
                last_speed_changed_at: Some(1_000.0),
                ..away_input(Some(700), None)
            },
            1_010.0,
        );

        assert_eq!(decision, ErvDecision::NoChange);
    }

    #[test]
    fn pressure_bias_change_rewrites_same_logical_speed() {
        let thresholds = ThresholdsConfig::default();
        let normal_to_negative = target_decision(
            &thresholds,
            &ErvPolicyInput {
                current_running: true,
                current_speed: VentilationSpeed::Quiet,
                current_negative_pressure: Some(false),
                target_negative_pressure: true,
                ..away_input(Some(700), None)
            },
            1_000.0,
            VentilationSpeed::Quiet,
            "pressure_bias_enable".to_string(),
            false,
        );
        assert_eq!(
            normal_to_negative,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Quiet,
                reason: "pressure_bias_enable".to_string(),
                bypass_dwell: false,
            }
        );

        let negative_to_normal = target_decision(
            &thresholds,
            &ErvPolicyInput {
                current_running: true,
                current_speed: VentilationSpeed::Quiet,
                current_negative_pressure: Some(true),
                target_negative_pressure: false,
                ..away_input(Some(700), None)
            },
            1_000.0,
            VentilationSpeed::Quiet,
            "pressure_bias_disable".to_string(),
            false,
        );
        assert_eq!(
            negative_to_normal,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Quiet,
                reason: "pressure_bias_disable".to_string(),
                bypass_dwell: false,
            }
        );
    }

    #[test]
    fn sustained_door_open_stops_running_erv() {
        let thresholds = ThresholdsConfig {
            erv_door_open_grace_seconds: 180,
            ..ThresholdsConfig::default()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                door_open: true,
                door_open_seconds: Some(181.0),
                current_running: true,
                current_speed: VentilationSpeed::Turbo,
                last_speed_changed_at: Some(1_000.0),
                ..away_input(Some(700), None)
            },
            1_181.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Off,
                reason: "safety_interlock".to_string(),
                bypass_dwell: true,
            }
        );
    }

    #[test]
    fn recent_door_close_suppresses_away_restart_while_entry_signals_settle() {
        let thresholds = ThresholdsConfig {
            min_away_seconds_before_erv: 0,
            erv_door_close_grace_seconds: 180,
            away_stale_flush_enabled: false,
            ..ThresholdsConfig::default()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        policy.away_start_at = Some(0.0);
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                door_closed_seconds: Some(2.0),
                ..away_input(Some(700), None)
            },
            1_002.0,
        );

        assert_eq!(decision, ErvDecision::NoChange);
    }

    #[test]
    fn manual_override_returns_target_without_device_write() {
        let thresholds = ThresholdsConfig::default();
        let mut policy = ErvPolicyState::new(&thresholds);
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                manual_override: Some(VentilationSpeed::Turbo),
                last_speed_changed_at: Some(1_000.0),
                ..away_input(Some(450), None)
            },
            1_001.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Turbo,
                reason: "manual_override".to_string(),
                bypass_dwell: true,
            }
        );
    }

    #[test]
    fn present_mode_uses_co2_hysteresis_and_ignores_tvoc() {
        let thresholds = ThresholdsConfig::default();
        let mut policy = ErvPolicyState::new(&thresholds);
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                occupancy: OccupancyState::Present,
                co2_ppm: Some(2_000),
                tvoc: Some(500),
                current_status_known: true,
                current_running: false,
                current_speed: VentilationSpeed::Off,
                current_negative_pressure: Some(false),
                target_negative_pressure: false,
                manual_override: None,
                door_open: false,
                door_open_seconds: None,
                door_closed_seconds: None,
                window_open: false,
                last_speed_changed_at: Some(1_000.0),
                bypass_dwell: false,
            },
            1_001.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Quiet,
                reason: "present_co2_critical_2000ppm".to_string(),
                bypass_dwell: true,
            }
        );

        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                occupancy: OccupancyState::Present,
                co2_ppm: Some(1_799),
                tvoc: Some(500),
                current_status_known: true,
                current_running: true,
                current_speed: VentilationSpeed::Quiet,
                current_negative_pressure: Some(false),
                target_negative_pressure: false,
                manual_override: None,
                door_open: false,
                door_open_seconds: None,
                door_closed_seconds: None,
                window_open: false,
                last_speed_changed_at: Some(1_000.0),
                bypass_dwell: true,
            },
            1_001.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Off,
                reason: "present_co2_hysteresis_1799ppm".to_string(),
                bypass_dwell: true,
            }
        );
    }

    #[test]
    fn post_renovation_present_high_tvoc_uses_quiet_until_present_target() {
        let thresholds = post_renovation_thresholds();
        let mut policy = ErvPolicyState::new(&thresholds);
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                occupancy: OccupancyState::Present,
                co2_ppm: Some(450),
                tvoc: Some(151),
                current_status_known: true,
                current_running: false,
                current_speed: VentilationSpeed::Off,
                current_negative_pressure: Some(false),
                target_negative_pressure: true,
                manual_override: None,
                door_open: false,
                door_open_seconds: None,
                door_closed_seconds: None,
                window_open: false,
                last_speed_changed_at: None,
                bypass_dwell: false,
            },
            1_001.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Quiet,
                reason: "post_renovation_present_tVOC=151".to_string(),
                bypass_dwell: true,
            }
        );

        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                occupancy: OccupancyState::Present,
                co2_ppm: Some(450),
                tvoc: Some(130),
                current_status_known: true,
                current_running: true,
                current_speed: VentilationSpeed::Medium,
                current_negative_pressure: Some(true),
                target_negative_pressure: true,
                manual_override: None,
                door_open: false,
                door_open_seconds: None,
                door_closed_seconds: None,
                window_open: false,
                last_speed_changed_at: Some(1_000.0),
                bypass_dwell: true,
            },
            1_001.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Quiet,
                reason: "post_renovation_present_tVOC=130".to_string(),
                bypass_dwell: true,
            }
        );

        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                occupancy: OccupancyState::Present,
                co2_ppm: Some(450),
                tvoc: Some(90),
                current_status_known: true,
                current_running: true,
                current_speed: VentilationSpeed::Medium,
                current_negative_pressure: Some(true),
                target_negative_pressure: true,
                manual_override: None,
                door_open: false,
                door_open_seconds: None,
                door_closed_seconds: None,
                window_open: false,
                last_speed_changed_at: Some(1_000.0),
                bypass_dwell: true,
            },
            1_001.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Off,
                reason: "post_renovation_present_tVOC_target=90".to_string(),
                bypass_dwell: true,
            }
        );

        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                occupancy: OccupancyState::Present,
                co2_ppm: Some(450),
                tvoc: Some(130),
                current_status_known: true,
                current_running: false,
                current_speed: VentilationSpeed::Off,
                current_negative_pressure: Some(false),
                target_negative_pressure: true,
                manual_override: None,
                door_open: false,
                door_open_seconds: None,
                door_closed_seconds: None,
                window_open: false,
                last_speed_changed_at: None,
                bypass_dwell: false,
            },
            1_001.0,
        );

        assert_eq!(decision, ErvDecision::NoChange);
    }

    #[test]
    fn post_renovation_present_target_sends_off_when_status_unknown() {
        let thresholds = post_renovation_thresholds();
        let mut policy = ErvPolicyState::new(&thresholds);
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                occupancy: OccupancyState::Present,
                co2_ppm: Some(450),
                tvoc: Some(117),
                current_status_known: false,
                current_running: false,
                current_speed: VentilationSpeed::Off,
                current_negative_pressure: None,
                target_negative_pressure: true,
                manual_override: None,
                door_open: false,
                door_open_seconds: None,
                door_closed_seconds: None,
                window_open: false,
                last_speed_changed_at: None,
                bypass_dwell: false,
            },
            1_001.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Off,
                reason: "post_renovation_present_tVOC_target=117".to_string(),
                bypass_dwell: false,
            }
        );
    }

    #[test]
    fn post_renovation_away_targets_tvoc_40_but_never_turns_off() {
        let thresholds = post_renovation_thresholds();
        let mut policy = ErvPolicyState::new(&thresholds);
        policy.away_start_at = Some(1_000.0);
        let decision = policy.decide_erv(&thresholds, away_input(Some(450), Some(151)), 1_100.0);

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Turbo,
                reason: "away_adaptive_turbo_tVOC=151".to_string(),
                bypass_dwell: false,
            }
        );

        policy.tvoc_away_ventilation_active = true;
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                current_running: true,
                current_speed: VentilationSpeed::Turbo,
                tvoc: Some(35),
                last_speed_changed_at: Some(2_000.0),
                ..away_input(Some(450), Some(35))
            },
            2_200.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Quiet,
                reason: "post_renovation_minimum_ventilation".to_string(),
                bypass_dwell: false,
            }
        );
    }

    #[test]
    fn post_renovation_tvoc_plateau_steps_down_to_quiet_floor() {
        let thresholds = post_renovation_thresholds();
        let mut policy = ErvPolicyState::new(&thresholds);
        policy.away_start_at = Some(0.0);
        policy.tvoc_away_ventilation_active = true;
        for index in 0..24 {
            let value = [55, 56, 54, 55][index % 4];
            policy.record_reading(
                &thresholds,
                index as f64 * 30.0,
                AirQualityReading {
                    co2_ppm: Some(450),
                    tvoc: Some(value),
                    temp_c: None,
                },
            );
        }

        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                current_running: true,
                current_speed: VentilationSpeed::Turbo,
                tvoc: Some(55),
                last_speed_changed_at: Some(1_600.0),
                ..away_input(Some(450), Some(55))
            },
            2_000.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Quiet,
                reason: "away_adaptive_quiet_tVOC=55".to_string(),
                bypass_dwell: false,
            }
        );
        assert!(policy.tvoc_plateau_detected);
    }

    #[test]
    fn expired_post_renovation_mode_restores_present_tvoc_ignore() {
        let thresholds = ThresholdsConfig {
            post_renovation_enabled: true,
            post_renovation_expires_at: Some("2020-01-01T00:00:00-07:00".to_string()),
            ..post_renovation_thresholds()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                occupancy: OccupancyState::Present,
                co2_ppm: Some(450),
                tvoc: Some(500),
                current_status_known: true,
                current_running: false,
                current_speed: VentilationSpeed::Off,
                current_negative_pressure: Some(false),
                target_negative_pressure: false,
                manual_override: None,
                door_open: false,
                door_open_seconds: None,
                door_closed_seconds: None,
                window_open: false,
                last_speed_changed_at: None,
                bypass_dwell: false,
            },
            1_700_000_000.0,
        );

        assert_eq!(decision, ErvDecision::NoChange);
    }

    #[test]
    fn away_settle_window_holds_prior_erv_state() {
        let thresholds = ThresholdsConfig {
            min_away_seconds_before_erv: 60,
            ..ThresholdsConfig::default()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        policy.away_start_at = Some(1_000.0);

        let decision = policy.decide_erv(&thresholds, away_input(Some(900), None), 1_030.0);

        assert_eq!(decision, ErvDecision::NoChange);
    }

    #[test]
    fn away_high_co2_falls_back_to_turbo_until_adaptive_history_exists() {
        let thresholds = ThresholdsConfig {
            min_away_seconds_before_erv: 0,
            away_stale_flush_enabled: false,
            ..ThresholdsConfig::default()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        policy.away_start_at = Some(0.0);

        let decision = policy.decide_erv(&thresholds, away_input(Some(700), None), 1_901.0);

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Turbo,
                reason: "away_refresh_CO2=700ppm".to_string(),
                bypass_dwell: false,
            }
        );
    }

    #[test]
    fn co2_plateau_latches_until_baseline_delta_release() {
        let thresholds = ThresholdsConfig {
            min_away_seconds_before_erv: 0,
            co2_plateau_release_delta_ppm: 100,
            away_stale_flush_enabled: false,
            ..ThresholdsConfig::default()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        policy.away_start_at = Some(0.0);
        for index in 0..24 {
            let value = [512, 513, 511, 512][index % 4];
            policy.record_reading(
                &thresholds,
                index as f64 * 30.0,
                AirQualityReading {
                    co2_ppm: Some(value),
                    tvoc: None,
                    temp_c: None,
                },
            );
        }

        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                current_running: true,
                current_speed: VentilationSpeed::Quiet,
                ..away_input(Some(512), None)
            },
            720.0,
        );
        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Off,
                reason: "co2_plateau".to_string(),
                bypass_dwell: false,
            }
        );
        assert!(policy.plateau_detected);
        assert_eq!(policy.outdoor_co2_baseline, Some(512));

        policy.record_reading(
            &thresholds,
            750.0,
            AirQualityReading {
                co2_ppm: Some(612),
                tvoc: None,
                temp_c: None,
            },
        );
        assert!(!policy.detect_co2_plateau(&thresholds));
        assert!(!policy.plateau_detected);
    }

    #[test]
    fn away_tvoc_high_falls_back_to_turbo_when_adaptive_history_is_missing() {
        let thresholds = ThresholdsConfig {
            min_away_seconds_before_erv: 0,
            away_stale_flush_enabled: false,
            ..ThresholdsConfig::default()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        policy.away_start_at = Some(0.0);

        let decision = policy.decide_erv(&thresholds, away_input(Some(450), Some(250)), 1_900.0);

        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Turbo,
                reason: "away_refresh_tVOC=250".to_string(),
                bypass_dwell: false,
            }
        );
        assert!(policy.tvoc_away_ventilation_active);
    }

    #[test]
    fn active_tvoc_ventilation_tolerates_missing_tvoc_reading() {
        let thresholds = ThresholdsConfig {
            min_away_seconds_before_erv: 0,
            away_stale_flush_enabled: false,
            ..ThresholdsConfig::default()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        policy.away_start_at = Some(0.0);
        policy.record_reading(
            &thresholds,
            1_900.0,
            AirQualityReading {
                co2_ppm: Some(450),
                tvoc: Some(250),
                temp_c: None,
            },
        );

        let decision = policy.decide_erv(&thresholds, away_input(Some(450), Some(250)), 1_900.0);
        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Turbo,
                reason: "away_refresh_tVOC=250".to_string(),
                bypass_dwell: false,
            }
        );
        assert!(policy.tvoc_away_ventilation_active);

        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                current_running: true,
                current_speed: VentilationSpeed::Turbo,
                tvoc: None,
                ..away_input(Some(450), None)
            },
            1_930.0,
        );

        assert_eq!(decision, ErvDecision::NoChange);
        assert!(policy.tvoc_away_ventilation_active);
    }

    #[test]
    fn stale_flush_runs_at_configured_speed_but_loses_to_co2_turbo() {
        let thresholds = ThresholdsConfig {
            min_away_seconds_before_erv: 0,
            away_stale_flush_enabled: true,
            away_stale_flush_interval_hours: 8,
            away_stale_flush_duration_minutes: 30,
            away_stale_flush_speed: "medium".to_string(),
            ..ThresholdsConfig::default()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        policy.room_closed_state_known = true;
        policy.room_closed_since = Some(0.0);
        policy.away_stale_flush_next_due_at = Some(100.0);

        let decision = policy.decide_erv(&thresholds, away_input(Some(450), Some(20)), 101.0);
        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Medium,
                reason: "away_stale_flush_medium".to_string(),
                bypass_dwell: false,
            }
        );

        let decision = policy.decide_erv(&thresholds, away_input(Some(700), Some(20)), 102.0);
        assert_eq!(
            decision,
            ErvDecision::SetSpeed {
                target_speed: VentilationSpeed::Turbo,
                reason: "away_refresh_CO2=700ppm".to_string(),
                bypass_dwell: false,
            }
        );
    }

    #[test]
    fn dwell_suppresses_non_bypassed_speed_change_without_side_effects() {
        let thresholds = ThresholdsConfig {
            erv_min_dwell_seconds: 180,
            min_away_seconds_before_erv: 0,
            away_stale_flush_enabled: false,
            ..ThresholdsConfig::default()
        };
        let mut policy = ErvPolicyState::new(&thresholds);
        let decision = policy.decide_erv(
            &thresholds,
            ErvPolicyInput {
                current_running: true,
                current_speed: VentilationSpeed::Quiet,
                last_speed_changed_at: Some(1_000.0),
                ..away_input(Some(450), None)
            },
            1_010.0,
        );

        assert_eq!(
            decision,
            ErvDecision::SuppressedByDwell {
                target_speed: VentilationSpeed::Off,
                reason: "air_quality_ok".to_string(),
            }
        );
    }

    fn bands(heat_on: i64, heat_off: i64, cool_off: i64, cool_on: i64) -> TemperatureBands {
        TemperatureBands {
            heat_on_temp_f: heat_on,
            heat_off_temp_f: heat_off,
            cool_off_temp_f: cool_off,
            cool_on_temp_f: cool_on,
            away_heat_on_temp_f: 55,
            away_heat_off_temp_f: 58,
        }
    }

    #[test]
    fn hvac_band_action_matches_python_helper() {
        let bands = bands(71, 75, 78, 81);
        assert_eq!(
            get_hvac_band_action(
                Some(75.2),
                HvacMode::Heat,
                OccupancyState::Present,
                false,
                68.0,
                &bands,
            ),
            Some(HvacBandAction::PauseHeat)
        );
        assert_eq!(
            get_hvac_band_action(
                Some(70.0),
                HvacMode::Off,
                OccupancyState::Away,
                true,
                68.0,
                &bands,
            ),
            None
        );
        assert_eq!(
            get_hvac_band_action(
                Some(81.1),
                HvacMode::Off,
                OccupancyState::Present,
                false,
                68.0,
                &bands,
            ),
            Some(HvacBandAction::StartCool)
        );
        assert_eq!(
            get_hvac_band_action(
                Some(78.0),
                HvacMode::Cool,
                OccupancyState::Present,
                false,
                68.0,
                &bands,
            ),
            Some(HvacBandAction::StopCool)
        );
    }

    #[test]
    fn hvac_band_starts_heat_from_off_without_a_prior_heat_pause() {
        let bands = bands(68, 72, 75, 78);
        let start = |temp_f, state, erv_running| {
            get_hvac_band_action(
                Some(temp_f),
                HvacMode::Off,
                state,
                erv_running,
                68.0,
                &bands,
            )
        };

        assert_eq!(
            start(67.5, OccupancyState::Present, false),
            Some(HvacBandAction::StartHeat)
        );
        assert_eq!(
            start(68.0, OccupancyState::Present, false),
            Some(HvacBandAction::StartHeat)
        );
        assert_eq!(start(68.1, OccupancyState::Present, false), None);
    }

    #[test]
    fn hvac_band_uses_away_setback_band_while_away() {
        let bands = bands(67, 69, 77, 80);
        let action = |temp_f, mode, erv_running| {
            get_hvac_band_action(
                Some(temp_f),
                mode,
                OccupancyState::Away,
                erv_running,
                68.0,
                &bands,
            )
        };

        // Below the present band but above the away band: stay off.
        assert_eq!(action(62.0, HvacMode::Off, false), None);
        assert_eq!(action(55.1, HvacMode::Off, false), None);
        // At or below the away heat-on temperature: heat, ERV or not.
        assert_eq!(
            action(55.0, HvacMode::Off, false),
            Some(HvacBandAction::StartHeat)
        );
        assert_eq!(
            action(54.0, HvacMode::Off, true),
            Some(HvacBandAction::StartHeat)
        );
        // Heat left running from a PRESENT stretch pauses at the away top.
        assert_eq!(
            action(58.0, HvacMode::Heat, false),
            Some(HvacBandAction::PauseHeat)
        );
        assert_eq!(action(57.9, HvacMode::Heat, false), None);
        // Never starts cooling while away.
        assert_eq!(action(85.0, HvacMode::Off, false), None);
    }
}

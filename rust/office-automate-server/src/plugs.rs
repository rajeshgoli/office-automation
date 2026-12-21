//! The switches the house apps show, whichever cloud they are on: HubSpace
//! smart plugs first, then Smart Life (Tuya) switches.

use anyhow::{Result, anyhow};
use serde_json::Value;

use crate::{
    config::{AppConfig, SmartLifeSwitchConfig},
    hubspace::{HubspaceClient, Plug, PlugControl},
    smart_life::{SmartLifeClient, auth_file_or_default, select_switches},
};

pub struct PlugClients {
    hubspace: Option<HubspaceClient>,
    smart_life: Option<SmartLifeSwitches>,
}

struct SmartLifeSwitches {
    client: SmartLifeClient,
    switches: Vec<SmartLifeSwitchConfig>,
}

/// One read of every cloud. `None` is a cloud that failed.
#[derive(Debug, Default)]
pub struct PlugRead {
    hubspace: Option<Vec<Plug>>,
    smart_life: Option<Vec<Plug>>,
    pub error: Option<String>,
}

impl PlugRead {
    /// The plugs to show: each cloud's fresh ones, or those of `last` when
    /// that cloud failed.
    pub fn merge(&self, last: &[Plug]) -> Vec<Plug> {
        let last_of = |smart_life: bool| {
            last.iter()
                .filter(|plug| matches!(plug.control, PlugControl::SmartLife { .. }) == smart_life)
                .cloned()
                .collect::<Vec<_>>()
        };
        let mut plugs = self.hubspace.clone().unwrap_or_else(|| last_of(false));
        plugs.extend(self.smart_life.clone().unwrap_or_else(|| last_of(true)));
        plugs
    }
}

impl PlugClients {
    /// `None` when the house is off or no plug or switch is configured.
    pub fn from_config(config: &AppConfig) -> Option<Self> {
        if !config.home.enabled {
            return None;
        }
        let hubspace = config
            .home
            .hubspace
            .is_configured()
            .then(|| HubspaceClient::new(&config.home.hubspace))
            .and_then(|client| {
                client
                    .inspect_err(|error| tracing::warn!("HubSpace plugs disabled: {error:#}"))
                    .ok()
            });
        let switches: Vec<_> = config
            .smart_life
            .switches
            .iter()
            .filter(|switch| !switch.device_id.trim().is_empty())
            .cloned()
            .collect();
        let smart_life = (!switches.is_empty()).then(|| SmartLifeSwitches {
            client: SmartLifeClient::new(
                config.smart_life.client_id.clone(),
                auth_file_or_default(config.erv.smart_life_auth_file.as_ref()),
            ),
            switches,
        });
        (hubspace.is_some() || smart_life.is_some()).then_some(Self {
            hubspace,
            smart_life,
        })
    }

    /// Reads every cloud at once.
    pub async fn read(&self) -> PlugRead {
        let hubspace = async {
            match &self.hubspace {
                Some(client) => client.plugs().await,
                None => Ok(Vec::new()),
            }
        };
        let smart_life = async {
            match &self.smart_life {
                Some(switches) => switches.read().await,
                None => Ok(Vec::new()),
            }
        };
        let (hubspace, smart_life) = tokio::join!(hubspace, smart_life);
        let errors: Vec<String> = [("HubSpace", &hubspace), ("Smart Life", &smart_life)]
            .into_iter()
            .filter_map(|(cloud, result)| {
                let error = result.as_ref().err()?;
                Some(format!("{cloud}: {error:#}"))
            })
            .collect();
        PlugRead {
            hubspace: hubspace.ok(),
            smart_life: smart_life.ok(),
            error: (!errors.is_empty()).then(|| errors.join("; ")),
        }
    }

    /// Turns a plug on or off in the cloud it is on.
    pub async fn set_power(&self, plug: &Plug, on: bool) -> Result<()> {
        match &plug.control {
            PlugControl::Hubspace {
                metadevice_id,
                function_class,
                function_instance,
            } => {
                self.hubspace
                    .as_ref()
                    .ok_or_else(|| anyhow!("HubSpace is not configured"))?
                    .set_power(
                        metadevice_id,
                        function_class,
                        function_instance.as_deref(),
                        on,
                    )
                    .await
            }
            PlugControl::SmartLife { device_id, code } => {
                self.smart_life
                    .as_ref()
                    .ok_or_else(|| anyhow!("no Smart Life switches are configured"))?
                    .client
                    .send_command(device_id, code, Value::Bool(on))
                    .await
            }
        }
    }
}

impl SmartLifeSwitches {
    async fn read(&self) -> Result<Vec<Plug>> {
        let ids: Vec<&str> = self
            .switches
            .iter()
            .map(|switch| switch.device_id.trim())
            .collect();
        let devices = self.client.devices(&ids).await?;
        Ok(select_switches(&devices, &self.switches))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plug(id: &str, on: bool, smart_life: bool) -> Plug {
        Plug {
            id: id.into(),
            name: id.into(),
            on: Some(on),
            available: true,
            control: if smart_life {
                PlugControl::SmartLife {
                    device_id: id.into(),
                    code: "switch_1".into(),
                }
            } else {
                PlugControl::Hubspace {
                    metadevice_id: id.into(),
                    function_class: "power".into(),
                    function_instance: None,
                }
            },
        }
    }

    #[test]
    fn a_failed_cloud_keeps_its_last_plugs_and_not_the_others() {
        let last = [plug("lamp", true, false), plug("wall", false, true)];
        let read = PlugRead {
            hubspace: None,
            smart_life: Some(vec![plug("wall", true, true)]),
            error: Some("HubSpace: down".into()),
        };
        assert_eq!(
            read.merge(&last),
            [plug("lamp", true, false), plug("wall", true, true)]
        );
        let read = PlugRead {
            hubspace: Some(Vec::new()),
            ..PlugRead::default()
        };
        assert_eq!(read.merge(&last), [plug("wall", false, true)]);
    }
}

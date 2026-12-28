//! Bluetooth Low Energy through BlueZ (D-Bus): listening to the advertisements and connecting.

use super::proto::{Error, Link, BEACON, PAIR_SERVICE, PAIR_SERVICE_ULTRA};
use futures_util::StreamExt;
use std::collections::HashMap;
use std::time::Duration;
use tokio::time::{timeout, timeout_at, Instant};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

type Props = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

const BLUEZ: &str = "org.bluez";
const DEVICE: &str = "org.bluez.Device1";
const CHAR: &str = "org.bluez.GattCharacteristic1";

const NO_SERVICE: Error = Error::Message("service missing");

fn err(e: impl std::fmt::Display) -> Error {
    Error::Ble(e.to_string())
}

/// Something heard from a Nuki device.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Advert {
    pub address: String,
    pub name: Option<String>,
    pub rssi: Option<i16>,
    /// From the iBeacon: true = the state changed and nobody has read it yet
    pub changed: Option<bool>,
    /// In pairing mode: Some(true) = Ultra/Go/5.0
    pub pairing: Option<bool>,
}

pub struct Bluetooth {
    bus: Connection,
    adapter: String,
    /// Only while searching: a queue that nobody empties would stop the whole D-Bus connection
    signals: Option<MessageStream>,
}

impl Bluetooth {
    pub async fn open() -> Result<Self, Error> {
        let bus = Connection::system().await.map_err(err)?;
        let objects = objects(&bus).await?;
        let adapter = objects
            .iter()
            .filter(|(_, i)| i.contains_key("org.bluez.Adapter1"))
            .map(|(p, _)| p.to_string())
            .min()
            .ok_or_else(|| Error::Ble("no adapter".into()))?;
        let bt = Bluetooth { bus, adapter, signals: None };
        bt.call(&bt.adapter, "org.freedesktop.DBus.Properties", "Set", &("org.bluez.Adapter1", "Powered", Value::from(true))).await?;
        Ok(bt)
    }

    async fn call<B: serde::Serialize + zbus::zvariant::DynamicType>(&self, path: &str, interface: &str, method: &str, body: &B) -> Result<zbus::Message, Error> {
        call(&self.bus, path, interface, method, body, 10).await
    }

    /// Turns the search on or off. With an address, BlueZ reports only that device.
    pub async fn scan(&mut self, on: bool, address: Option<&str>) -> Result<(), Error> {
        if on == self.signals.is_some() {
            return Ok(());
        }
        if on {
            let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(BLUEZ).map_err(err)?.build();
            let signals = MessageStream::for_match_rule(rule, &self.bus, Some(512)).await.map_err(err)?;
            // every advertisement is wanted, not only the first: the state flag is in there
            let mut filter: HashMap<&str, Value> = HashMap::from([("Transport", "le".into()), ("DuplicateData", true.into())]);
            if let Some(a) = address {
                filter.insert("Pattern", a.into());
            }
            self.call(&self.adapter, "org.bluez.Adapter1", "SetDiscoveryFilter", &(filter,)).await?;
            self.call(&self.adapter, "org.bluez.Adapter1", "StartDiscovery", &()).await?;
            self.signals = Some(signals);
        } else {
            self.signals = None;
            let _ = self.call(&self.adapter, "org.bluez.Adapter1", "StopDiscovery", &()).await;
        }
        Ok(())
    }

    /// Next advertisement heard, while the search is on. Never ends by itself, except if BlueZ goes away.
    pub async fn next(&mut self) -> Result<Advert, Error> {
        let Some(signals) = &mut self.signals else { return std::future::pending().await };
        loop {
            let m = signals.next().await.ok_or_else(|| Error::Ble("BlueZ stopped".into()))?.map_err(err)?;
            let header = m.header();
            let member = header.member().map(|m| m.to_string()).unwrap_or_default();
            let (path, props) = match member.as_str() {
                "InterfacesAdded" => {
                    let Ok((path, mut i)) = m.body().deserialize::<(OwnedObjectPath, HashMap<String, Props>)>() else { continue };
                    let Some(p) = i.remove(DEVICE) else { continue };
                    (path.to_string(), p)
                }
                "PropertiesChanged" => {
                    let Ok((i, p, _)) = m.body().deserialize::<(String, Props, Vec<String>)>() else { continue };
                    if i == "org.bluez.Adapter1" && p.get("Powered").and_then(|v| bool::try_from(v).ok()) == Some(false) {
                        return Err(Error::Ble("turned off".into()));
                    }
                    if i != DEVICE {
                        continue;
                    }
                    (header.path().map(|p| p.to_string()).unwrap_or_default(), p)
                }
                _ => continue,
            };
            if let Some(a) = advert(&path, &props) {
                return Ok(a);
            }
        }
    }

    fn device(&self, address: &str) -> String {
        format!("{}/dev_{}", self.adapter, address.replace(':', "_"))
    }

    /// Connects and enables the messages of a characteristic. Gives up at `end`.
    pub async fn connect(&mut self, address: &str, uuid: &str, end: Instant) -> Result<Gatt, Error> {
        let path = self.device(address);
        if !objects(&self.bus).await?.keys().any(|p| p.as_str() == path) {
            // BlueZ forgets the devices it has not heard for a while
            self.scan(true, Some(address)).await?;
            let found = timeout_at(end.min(Instant::now() + Duration::from_secs(20)), async {
                while self.next().await?.address != address {}
                Ok::<_, Error>(())
            });
            found.await.map_err(|_| Error::Ble("lock out of reach".into()))??;
        }
        // several chips cannot connect while they are searching
        self.scan(false, None).await?;

        let mut last = Error::Timeout;
        for attempt in 0..4 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
            let left = end.saturating_duration_since(Instant::now()).as_secs();
            if left == 0 {
                break;
            }
            match call(&self.bus, &path, DEVICE, "Connect", &(), left.min(12)).await {
                Ok(_) => match self.subscribe(&path, uuid).await {
                    Ok(g) => return Ok(g),
                    Err(e) if e == NO_SERVICE => {
                        // the services depend on the mode of the lock, and BlueZ remembers the old ones
                        let device = OwnedObjectPath::try_from(path.as_str()).map_err(err)?;
                        let _ = self.call(&self.adapter, "org.bluez.Adapter1", "RemoveDevice", &(device,)).await;
                        return Err(e);
                    }
                    Err(e) => last = e,
                },
                Err(e) => last = e,
            }
            let _ = call(&self.bus, &path, DEVICE, "Disconnect", &(), 5).await;
        }
        Err(last)
    }

    async fn subscribe(&self, path: &str, uuid: &str) -> Result<Gatt, Error> {
        let end = Instant::now() + Duration::from_secs(12);
        let characteristic = loop {
            let all = objects(&self.bus).await?;
            let device = all.iter().find(|(p, _)| p.as_str() == path).and_then(|(_, i)| i.get(DEVICE));
            let flag = |k: &str| device.and_then(|d| d.get(k)).and_then(|v| bool::try_from(v).ok()).unwrap_or(false);
            if !flag("Connected") {
                return Err(Error::Ble("connection lost".into()));
            }
            if flag("ServicesResolved") {
                let found = all.iter().find(|(p, i)| p.as_str().starts_with(path) && i.get(CHAR).is_some_and(|c| string(c, "UUID").as_deref() == Some(uuid)));
                break found.map(|(p, _)| p.to_string()).ok_or(NO_SERVICE)?;
            }
            if Instant::now() > end {
                return Err(Error::Timeout);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(BLUEZ)
            .map_err(err)?
            .interface("org.freedesktop.DBus.Properties")
            .map_err(err)?
            .path_namespace(path.to_string())
            .map_err(err)?
            .build();
        let signals = MessageStream::for_match_rule(rule, &self.bus, Some(256)).await.map_err(err)?;
        self.call(&characteristic, CHAR, "StartNotify", &()).await?;
        Ok(Gatt { bus: self.bus.clone(), device: path.to_string(), characteristic, signals })
    }
}

/// An open connection. It must be closed with `close`.
pub struct Gatt {
    bus: Connection,
    device: String,
    characteristic: String,
    signals: MessageStream,
}

impl Gatt {
    /// Closes the connection and waits until it is really down: while it is up the lock does not advertise.
    pub async fn close(self) {
        let _ = call(&self.bus, &self.characteristic, CHAR, "StopNotify", &(), 2).await;
        let _ = call(&self.bus, &self.device, DEVICE, "Disconnect", &(), 5).await;
    }
}

impl Link for Gatt {
    async fn send(&mut self, data: &[u8]) -> Result<(), Error> {
        let options: HashMap<&str, Value> = HashMap::from([("type", "request".into())]);
        call(&self.bus, &self.characteristic, CHAR, "WriteValue", &(data, options), 5).await.map(|_| ())
    }

    async fn recv(&mut self, wait: Duration) -> Result<Vec<u8>, Error> {
        let end = Instant::now() + wait;
        loop {
            let m = timeout_at(end, self.signals.next()).await.map_err(|_| Error::Timeout)?;
            let m = m.ok_or_else(|| Error::Ble("BlueZ stopped".into()))?.map_err(err)?;
            let Ok((interface, mut p, _)) = m.body().deserialize::<(String, Props, Vec<String>)>() else { continue };
            let path = m.header().path().map(|p| p.to_string()).unwrap_or_default();
            if interface == DEVICE && path == self.device && p.get("Connected").and_then(|v| bool::try_from(v).ok()) == Some(false) {
                return Err(Error::Ble("connection lost".into()));
            }
            if interface == CHAR && path == self.characteristic {
                if let Some(v) = p.remove("Value").and_then(|v| Vec::<u8>::try_from(v).ok()) {
                    return Ok(v);
                }
            }
        }
    }
}

async fn call<B: serde::Serialize + zbus::zvariant::DynamicType>(bus: &Connection, path: &str, interface: &str, method: &str, body: &B, secs: u64) -> Result<zbus::Message, Error> {
    match timeout(Duration::from_secs(secs), bus.call_method(Some(BLUEZ), path, Some(interface), method, body)).await {
        Err(_) => Err(Error::Timeout),
        Ok(Err(zbus::Error::MethodError(name, text, _))) => Err(Error::Ble(text.unwrap_or_else(|| name.to_string()))),
        Ok(r) => r.map_err(err),
    }
}

async fn objects(bus: &Connection) -> Result<Objects, Error> {
    let m = call(bus, "/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", &(), 10).await?;
    m.body().deserialize().map_err(err)
}

fn string(p: &Props, key: &str) -> Option<String> {
    p.get(key).and_then(|v| <&str>::try_from(v).ok()).map(String::from)
}

/// Reads what BlueZ reports about a device; None if it is not a Nuki lock.
fn advert(path: &str, p: &Props) -> Option<Advert> {
    let address = path.rsplit_once("/dev_")?.1.split('/').next()?.replace('_', ":");
    let mut a = Advert { address, name: string(p, "Name"), rssi: p.get("RSSI").and_then(|v| i16::try_from(v).ok()), ..Default::default() };
    let data = |k: &str| p.get(k).and_then(|v| v.try_clone().ok());
    if let Some(m) = data("ManufacturerData").and_then(|v| HashMap::<u16, OwnedValue>::try_from(v).ok()) {
        let beacon = m.get(&0x4c).and_then(|v| v.try_clone().ok()).and_then(|v| Vec::<u8>::try_from(v).ok());
        // prefix (18), major and minor = Nuki ID (4), transmit power: its lowest bit is the flag
        a.changed = beacon.filter(|b| b.len() == 23 && b.starts_with(&BEACON)).map(|b| b[22] & 1 == 1);
    }
    if let Some(s) = data("ServiceData").and_then(|v| HashMap::<String, OwnedValue>::try_from(v).ok()) {
        a.pairing = if s.contains_key(PAIR_SERVICE) { Some(false) } else { s.contains_key(PAIR_SERVICE_ULTRA).then_some(true) };
    }
    (a.changed.is_some() || a.pairing.is_some() || a.rssi.is_some()).then_some(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a tablet, without commands to the lock:
    /// `NUKI=<address> <test binary> --ignored --nocapture real_lock`
    #[tokio::test]
    #[ignore]
    async fn real_lock() {
        let address = std::env::var("NUKI").expect("NUKI=<address>");
        let mut bt = Bluetooth::open().await.unwrap();
        bt.scan(true, Some(&address)).await.unwrap();
        for _ in 0..5 {
            println!("{:?}", timeout(Duration::from_secs(30), bt.next()).await.unwrap().unwrap());
        }
        let start = Instant::now();
        let r = bt.connect(&address, super::super::proto::USER_CHAR, start + Duration::from_secs(30)).await;
        println!("connection: {:?} after {:?}", r.as_ref().map(|_| ()).map_err(Error::log), start.elapsed());
        if let Ok(link) = r {
            link.close().await;
        }
    }
}

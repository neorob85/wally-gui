//! Client MQTT in un thread separato. I messaggi arrivano alla UI tramite una callback;
//! dopo ogni (ri)connessione si iscrive di nuovo a tutti i topic del layout.

use rumqttc::{Client, Event, Incoming, MqttOptions, QoS};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::config::MqttConfig;

pub enum Msg {
    Connected,
    Disconnected(String),
    /// topic, valore, e se è un valore conservato dal broker (non un aggiornamento di adesso)
    Publish(String, String, bool),
}

#[derive(Clone)]
pub struct Mqtt {
    client: Client,
    topics: Arc<Mutex<BTreeSet<String>>>,
}

impl Mqtt {
    pub fn start(cfg: &MqttConfig, on_msg: impl Fn(Msg) + Send + 'static) -> Mqtt {
        let mut opts = MqttOptions::new(cfg.client_id.clone(), cfg.host.clone(), cfg.port);
        opts.set_keep_alive(Duration::from_secs(30));
        opts.set_max_packet_size(512 * 1024, 64 * 1024);
        if !cfg.username.is_empty() {
            opts.set_credentials(cfg.username.clone(), cfg.password.clone());
        }
        let (client, mut connection) = Client::new(opts, 1024);

        let topics = Arc::new(Mutex::new(BTreeSet::<String>::new()));

        let mqtt = Mqtt { client: client.clone(), topics: topics.clone() };
        std::thread::Builder::new()
            .name("mqtt".into())
            .spawn(move || {
                for event in connection.iter() {
                    match event {
                        Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                            for t in topics.lock().unwrap().iter() {
                                let _ = client.try_subscribe(t.clone(), QoS::AtMostOnce);
                            }
                            on_msg(Msg::Connected);
                        }
                        Ok(Event::Incoming(Incoming::Publish(p))) => {
                            let topic = String::from_utf8_lossy(p.topic.as_ref()).into_owned();
                            let payload = String::from_utf8_lossy(&p.payload).into_owned();
                            on_msg(Msg::Publish(topic, payload, p.retain));
                        }
                        Ok(_) => {}
                        Err(e) => {
                            on_msg(Msg::Disconnected(e.to_string()));
                            std::thread::sleep(Duration::from_secs(3)); // poi rumqttc riprova
                        }
                    }
                }
            })
            .expect("thread mqtt");
        mqtt
    }

    /// Sostituisce l'elenco dei topic: si iscrive a quelli nuovi e lascia quelli non più usati.
    pub fn set_topics(&self, new: BTreeSet<String>) {
        let mut cur = self.topics.lock().unwrap();
        for t in cur.difference(&new) {
            let _ = self.client.try_unsubscribe(t.clone());
        }
        for t in new.difference(&cur) {
            let _ = self.client.try_subscribe(t.clone(), QoS::AtMostOnce);
        }
        *cur = new;
    }

    pub fn publish(&self, topic: &str, payload: &str) {
        println!("→ {topic} = {payload}");
        if let Err(e) = self.client.try_publish(topic, QoS::AtLeastOnce, false, payload.as_bytes().to_vec()) {
            eprintln!("pubblicazione fallita su {topic}: {e}");
        }
    }
}

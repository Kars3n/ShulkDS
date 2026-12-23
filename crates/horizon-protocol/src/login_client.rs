//! The client's half of the 26.4 login (docs: `ClientHandshakePacketListenerImpl`):
//! switching on the connection options the server names. The client and the
//! proxy's connection to its game (where the proxy is the client) run this one code.
use crate::{
    Result,
    connection::Connection,
    crypto::{
        KeyExchange, OPTION_COMPRESSION, OPTION_ENCRYPTION, Peer, SessionInfo, SessionKeys, Side,
        public_key_from_der,
    },
    packets::login,
};

/// Prepare the reply before session authentication. The caller sends it only
/// after satisfying the server's authentication request.
pub fn key_exchange(hello: &login::Key, name: &str) -> Result<(SessionKeys, login::ClientKey)> {
    let server_key = public_key_from_der(&hello.public_key)?;
    let exchange = KeyExchange::generate()?;
    let shared = exchange.agree(&server_key)?;
    let client_der = exchange.public_key_der();
    let keys = SessionKeys::derive(
        &shared,
        SessionInfo {
            protocol: crate::PROTOCOL_VERSION,
            salt: hello.salt,
            authentication_requested: hello.should_authenticate,
        },
        Peer {
            name: &hello.server_id,
            key_der: &hello.public_key,
        },
        Peer {
            name,
            key_der: &client_der,
        },
    );
    let reply = login::ClientKey {
        client_key: client_der.to_vec(),
        signature: keys.integrity_digest(),
    };
    Ok((keys, reply))
}

/// `ClientHandshakePacketListenerImpl.applyConnectionOptions`: each option applies
/// inbound, then `response` goes out, then it applies outbound. Both `ApplyOptions`
/// and `LoginFinished` use it.
pub fn apply_connection_options(
    c: &mut Connection,
    options: u8,
    pending_compression: Option<i32>,
    pending_keys: Option<&SessionKeys>,
    response: &[u8],
) -> Result<()> {
    let compression = if options & OPTION_COMPRESSION != 0 {
        Some(
            pending_compression
                .ok_or_else(|| crate::Error::new("compression was enabled without a threshold"))?,
        )
    } else {
        None
    };
    let encryption = if options & OPTION_ENCRYPTION != 0 {
        let keys = pending_keys
            .ok_or_else(|| crate::Error::new("encryption was enabled before the key exchange"))?;
        Some((keys.stream_keys(Side::B), keys.iv_pair()))
    } else {
        None
    };
    if let Some(threshold) = compression {
        c.set_compression_inbound(threshold);
    }
    if let Some(((inbound, _), (server_to_client, _))) = &encryption {
        c.enable_inbound_encryption(inbound, server_to_client);
    }
    c.send(response)?;
    if let Some(threshold) = compression {
        c.set_compression_outbound(threshold);
    }
    if let Some(((_, outbound), (_, client_to_server))) = &encryption {
        c.enable_outbound_encryption(outbound, client_to_server);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        connection::Pipe,
        login_server,
        packets::{Empty, configuration as cfg},
    };
    use std::time::Duration;

    #[test]
    fn options_need_their_negotiated_parameters() {
        let (a, _b) = Pipe::pair();
        let mut client = Connection::local(a);
        let ack = login::Serverbound::OptionsApplied(Empty).encode();
        for option in [OPTION_COMPRESSION, OPTION_ENCRYPTION] {
            assert!(apply_connection_options(&mut client, option, None, None, &ack).is_err());
        }
    }

    #[test]
    fn encrypted_login_switches_compression_only_after_the_acknowledgment() {
        let (a, b) = Pipe::pair();
        let mut client = Connection::local(a);
        let mut server = Connection::local(b);
        for connection in [&client, &server] {
            connection
                .reader
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
        }
        let worker = std::thread::spawn(move || {
            let key = KeyExchange::generate().unwrap();
            let keys =
                login_server::key_exchange(&mut server, &key, &key.public_key_der(), "Tester")
                    .unwrap();
            login_server::apply_encryption(&mut server, &keys).unwrap();
            server
                .send(
                    &login::Clientbound::SetupCompression(login::SetupCompression { threshold: 1 })
                        .encode(),
                )
                .unwrap();
            server
                .send(
                    &login::Clientbound::LoginFinished(login::LoginFinished {
                        profile: login::GameProfile {
                            uuid: 1,
                            name: "Tester".into(),
                            properties: vec![],
                        },
                        session: 2,
                        options: OPTION_COMPRESSION,
                    })
                    .encode(),
                )
                .unwrap();
            let (id, bytes) = server.recv().unwrap();
            assert_eq!(
                login::Serverbound::decode(id, &bytes).unwrap(),
                login::Serverbound::LoginAcknowledged(Empty)
            );
            server.set_compression(1);
            server
                .send(&cfg::Clientbound::Ping(cfg::Ping { id: 42 }).encode())
                .unwrap();
            let (id, bytes) = server.recv().unwrap();
            assert_eq!(
                cfg::Serverbound::decode(id, &bytes).unwrap(),
                cfg::Serverbound::Pong(cfg::Ping { id: 42 })
            );
            keys.authentication_digest()
        });
        let read_login = |client: &mut Connection| {
            let (id, bytes) = client.recv().unwrap();
            login::Clientbound::decode(id, &bytes).unwrap()
        };
        let login::Clientbound::Key(hello) = read_login(&mut client) else {
            panic!()
        };
        let (keys, reply) = key_exchange(&hello, "Tester").unwrap();
        client
            .send(&login::Serverbound::Key(reply).encode())
            .unwrap();
        let login::Clientbound::ApplyOptions(enable) = read_login(&mut client) else {
            panic!()
        };
        apply_connection_options(
            &mut client,
            enable.options,
            None,
            Some(&keys),
            &login::Serverbound::OptionsApplied(Empty).encode(),
        )
        .unwrap();
        let login::Clientbound::SetupCompression(compression) = read_login(&mut client) else {
            panic!()
        };
        let login::Clientbound::LoginFinished(finished) = read_login(&mut client) else {
            panic!()
        };
        apply_connection_options(
            &mut client,
            finished.options,
            Some(compression.threshold),
            None,
            &login::Serverbound::LoginAcknowledged(Empty).encode(),
        )
        .unwrap();
        let (id, bytes) = client.recv().unwrap();
        let cfg::Clientbound::Ping(ping) = cfg::Clientbound::decode(id, &bytes).unwrap() else {
            panic!()
        };
        client.send(&cfg::Serverbound::Pong(ping).encode()).unwrap();
        assert_eq!(keys.authentication_digest(), worker.join().unwrap());
    }
}

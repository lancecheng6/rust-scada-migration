use std::env;
use std::fs;
use std::net::SocketAddr;

use s7comm::Area;
use s7comm::server::{Memory, Server};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let listen = argument(&args, "--listen")
        .unwrap_or_else(|| "127.0.0.1:1102".into())
        .parse::<SocketAddr>()?;
    let output = argument(&args, "--frames-out").unwrap_or_else(|| "frames.hex".into());

    let memory = Memory::new();
    memory.add_db(1, 256);
    let mut seed = [0_u8; 36];
    seed[0] = 0b0000_0011;
    seed[2] = 1;
    seed[4..8].copy_from_slice(&4.8_f32.to_be_bytes());
    memory.write(Area::DataBlock(1), 0, &seed)?;
    let server = Server::bind("127.0.0.1:0", memory).await?;
    let upstream_address = server.local_addr()?;
    let server_task = tokio::spawn(server.run());

    let listener = TcpListener::bind(listen).await?;
    println!("READY {}", listener.local_addr()?);
    let (client, _) = listener.accept().await?;
    let upstream = TcpStream::connect(upstream_address).await?;
    client.set_nodelay(true)?;
    upstream.set_nodelay(true)?;

    let (mut client_read, mut client_write) = client.into_split();
    let (mut upstream_read, mut upstream_write) = upstream.into_split();

    let record_task = tokio::spawn(async move {
        let mut frames = Vec::new();
        loop {
            let mut header = [0_u8; 4];
            match client_read.read_exact(&mut header).await {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(error) => return Err(error),
            }
            if header[0] != 0x03 || header[1] != 0x00 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "client frame is not TPKT v3",
                ));
            }
            let length = u16::from_be_bytes([header[2], header[3]]) as usize;
            if !(4..=4096).contains(&length) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("invalid TPKT length {length}"),
                ));
            }
            let mut frame = vec![0_u8; length];
            frame[..4].copy_from_slice(&header);
            client_read.read_exact(&mut frame[4..]).await?;
            upstream_write.write_all(&frame).await?;
            frames.push(frame);
        }
        upstream_write.shutdown().await?;
        Ok::<_, std::io::Error>(frames)
    });

    let relay_task = tokio::spawn(async move {
        let mut buffer = [0_u8; 8192];
        loop {
            let count = upstream_read.read(&mut buffer).await?;
            if count == 0 {
                break;
            }
            client_write.write_all(&buffer[..count]).await?;
        }
        Ok::<_, std::io::Error>(())
    });

    let frames = record_task.await??;
    let _ = relay_task.await;
    server_task.abort();
    let encoded = frames
        .iter()
        .map(|frame| hex_encode(frame))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(output, encoded)?;
    Ok(())
}

fn argument(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find_map(|pair| (pair[0] == name).then(|| pair[1].clone()))
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

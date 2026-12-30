//! A private loopback launcher. No remote bind address or token provisioning.
#[cfg(not(feature="private-edition-http"))]
use bibledesk_api::Reader;
use std::io;
#[cfg(not(feature="private-edition-http"))]
use std::net::Ipv4Addr;

#[cfg(feature="private-edition-http")]
#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    bibledesk_api::private_editions::http::run(std::env::args_os().skip(1).collect()).await
}

#[cfg(not(feature="private-edition-http"))]
#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [flag] if flag == "--version") {
        print!("{}", bibledesk_api::RELEASE_JSON);
        return Ok(());
    }
    #[cfg(feature = "mobile-preview")]
    if matches!(args.as_slice(), [flag] if flag == "--mobile-preview") {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?;
        let app = bibledesk_api::mobile::preview(addr.to_string())?;
        println!("http://{addr}/mobile/");
        return axum::serve(listener, app).await;
    }
    // Fixed private loopback for a co-located same-origin website gateway.
    // This explicit mode can never load a sync store, church instance or public listener.
    if let [flag, value] = args.as_slice() {
        if flag == "--gateway-loopback" {
            let port = value
                .to_str()
                .and_then(|v| v.parse::<u16>().ok().filter(|p| *p >= 1024 && p.to_string() == v))
                .ok_or_else(|| io::Error::other("Expected a fixed port 1024..65535"))?;
            let reader = Reader::open()?;
            let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
            let authority = listener.local_addr()?.to_string();
            #[cfg(feature = "sync-http")]
            let app = bibledesk_api::server::router(reader, authority.clone(), None)?;
            #[cfg(not(feature = "sync-http"))]
            let app = bibledesk_api::server::router(reader, authority.clone())?;
            println!("http://{authority}");
            return axum::serve(listener, app).await;
        }
    }
    let reader = Reader::open()?;
    #[cfg(feature = "sync-http")]
    let store = match args.as_slice() {
        [] => None,
        [flag, folder, deployment] if flag == "--sync-local" => {
            let id = deployment
                .to_str()
                .ok_or_else(|| io::Error::other("Invalid deployment"))?;
            Some(bibledesk_api::sync::Store::reopen_local(
                std::path::Path::new(folder),
                id,
                &reader,
            )?)
        }
        _ => {
            return Err(io::Error::other(
                "Expected --sync-local <existing folder> <deployment>",
            ))
        }
    };
    #[cfg(not(feature = "sync-http"))]
    if !args.is_empty() {
        return Err(io::Error::other("Guest reader only"));
    }
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let authority = listener.local_addr()?.to_string();
    #[cfg(feature = "sync-http")]
    let app = bibledesk_api::server::router(reader, authority.clone(), store)?;
    #[cfg(not(feature = "sync-http"))]
    let app = bibledesk_api::server::router(reader, authority.clone())?;
    println!("http://{authority}");
    axum::serve(listener, app).await
}

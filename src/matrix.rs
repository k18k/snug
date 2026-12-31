use matrix_sdk::{Client, config::SyncSettings, reqwest::Url};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

pub async fn sign_in(homeserver: &str, username: &str, password: &str) -> Result<Client, Error> {
    let client = Client::new(Url::parse(homeserver)?).await?;
    client
        .matrix_auth()
        .login_username(username, password)
        .await?;
    Ok(client)
}

/// Waits for news from the server, then gives the names of the joined rooms, sorted.
pub async fn next_room_names(client: &Client) -> Result<Vec<String>, Error> {
    client.sync_once(SyncSettings::default()).await?;
    let mut names: Vec<String> = client
        .joined_rooms()
        .iter()
        .map(|room| room.name().unwrap_or("Unnamed room".to_string()))
        .collect();
    names.sort();
    Ok(names)
}

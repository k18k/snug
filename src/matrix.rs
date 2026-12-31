use matrix_sdk::{Client, reqwest::Url};

pub async fn sign_in(
    homeserver: &str,
    username: &str,
    password: &str,
) -> Result<Client, Box<dyn std::error::Error + Send + Sync>> {
    let client = Client::new(Url::parse(homeserver)?).await?;
    client
        .matrix_auth()
        .login_username(username, password)
        .await?;
    Ok(client)
}

pub fn room_names(client: &Client) -> Vec<matrix_sdk::Room> {
    client.rooms()
}

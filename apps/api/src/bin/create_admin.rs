use std::io::{self, Write};

use newtonbotics_api::{auth::email::is_allowed_signup_email, config::Config, db::init_pool};
use sqlx::Row;
use uuid::Uuid;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let email = prompt("Admin email: ")?.trim().to_lowercase();
    let name = prompt("Admin name: ")?.trim().to_owned();
    if email.is_empty() || name.is_empty() {
        return Err("Email and name are required".into());
    }
    if !is_allowed_signup_email(&email) {
        return Err(
            "Use an @nst.rishihood.edu.in email or an address on a Rishihood subdomain".into(),
        );
    }

    let config = Config::from_env()?;
    let pool = init_pool(&config.database_url).await?;
    let row = sqlx::query(
        "INSERT INTO user_accounts (id, email, email_verified, name, role, account_status) \
         VALUES ($1, $2, true, $3, 'ADMIN', 'ACTIVE') \
         ON CONFLICT (email) DO UPDATE SET \
             email_verified = true, name = EXCLUDED.name, role = 'ADMIN', \
             account_status = 'ACTIVE', rejection_reason = NULL, updated_at = now(), \
             password_hash = CASE WHEN user_accounts.email_verified \
                 THEN user_accounts.password_hash ELSE NULL END \
         RETURNING id, email",
    )
    .bind(Uuid::new_v4())
    .bind(email)
    .bind(name)
    .fetch_one(&pool)
    .await?;
    let id: Uuid = row.try_get("id")?;
    // A password set on a never-verified account was chosen by whoever registered that
    // address first, not by the operator, so it is cleared above; any link issued to that
    // account is dropped too so nothing from before the promotion stays redeemable.
    sqlx::query("DELETE FROM auth_tokens WHERE user_id = $1 AND used_at IS NULL")
        .bind(id)
        .execute(&pool)
        .await?;
    let email: String = row.try_get("email")?;
    println!(
        "Admin account ready: {email} ({id}). No password was set; use a configured sign-in method."
    );
    pool.close().await;
    Ok(())
}

fn prompt(label: &str) -> Result<String, io::Error> {
    print!("{label}");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(input)
}

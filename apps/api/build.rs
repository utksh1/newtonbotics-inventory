// `sqlx::migrate!` embeds the migration files at compile time; without this, adding a new
// migration alone does not trigger a rebuild and the new file is silently left out.
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}

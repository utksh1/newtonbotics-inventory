/// Signup accepts the campus domain and subdomains of the institution domain.
pub fn is_allowed_signup_email(email: &str) -> bool {
    let Some((local, domain)) = email.trim().split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.is_empty() || domain.contains('@') {
        return false;
    }

    let domain = domain.to_ascii_lowercase();
    if domain == "nst.rishihood.edu.in" {
        return true;
    }
    let Some(subdomains) = domain.strip_suffix(".rishihood.edu.in") else {
        return false;
    };
    !subdomains.is_empty()
        && subdomains.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-')
        })
}

#[cfg(test)]
mod tests {
    use super::is_allowed_signup_email;

    #[test]
    fn accepts_campus_and_nested_institution_subdomains() {
        for email in [
            "student@nst.rishihood.edu.in",
            "student@robotics.rishihood.edu.in",
            "student@lab.robotics.rishihood.edu.in",
        ] {
            assert!(is_allowed_signup_email(email), "{email}");
        }
    }

    #[test]
    fn rejects_base_domain_and_domain_suffix_lookalikes() {
        for email in [
            "student@rishihood.edu.in",
            "student@notrishihood.edu.in",
            "student@rishihood.edu.in.attacker.com",
            "student@.rishihood.edu.in",
            "student@lab..rishihood.edu.in",
        ] {
            assert!(!is_allowed_signup_email(email), "{email}");
        }
    }
}

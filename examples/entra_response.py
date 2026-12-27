"""Local validation of the bearer metadata returned by MSAL in both desktop flows."""


def bearer_credentials(result):
    """Return token and lifetime for local use, or None for an unusable response."""
    if not isinstance(result, dict) or 'error' in result:
        return None
    token = result.get('access_token')
    kind = result.get('token_type')
    lifetime = result.get('expires_in')
    if isinstance(lifetime, str) and len(lifetime) <= 9 and lifetime.isascii() and lifetime.isdecimal():
        lifetime = int(lifetime)
    if (not isinstance(token, str) or not token or not token.isascii()
            or not token.isprintable() or ' ' in token
            or not isinstance(kind, str) or kind.lower() != 'bearer'
            or type(lifetime) is not int or not 0 < lifetime <= 999_999_999):
        return None
    return token, lifetime

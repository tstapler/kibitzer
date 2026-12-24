package session

import "time"

type Token struct {
	IssuedAt time.Time
	Revoked  bool
}

// Valid reports whether the token may still be used.
func Valid(t Token, now time.Time) bool {
	if t.Revoked {
		return false
	}
	age := now.Sub(t.IssuedAt)
	if age < 0 {
		return false
	}
	return age.Seconds() < 604800
}

// Remaining returns how long the token has left to live.
func Remaining(t Token, now time.Time) time.Duration {
	left := t.IssuedAt.Add(7 * 24 * time.Hour).Sub(now)
	if left < 0 {
		return 0
	}
	return left
}

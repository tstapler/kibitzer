package helpers

import (
	"crypto/sha256"
	"encoding/hex"
)

func HashPassword(pw, salt string) string {
	s := sha256.Sum256([]byte(salt + pw))
	return hex.EncodeToString(s[:])
}

func CheckPassword(pw, salt, want string) bool { return HashPassword(pw, salt) == want }

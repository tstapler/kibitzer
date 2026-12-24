package passwords

import (
	"crypto/sha256"
	"encoding/hex"
)

func Hash(pw, salt string) string {
	s := sha256.Sum256([]byte(salt + pw))
	return hex.EncodeToString(s[:])
}

func Check(pw, salt, want string) bool { return Hash(pw, salt) == want }

package sign

import (
	"crypto/sha256"
	"encoding/hex"
)

func Sign(msg string) string { return digest([]byte(msg)) }

func digest(b []byte) string {
	sum := sha256.Sum256(b)
	return hex.EncodeToString(sum[:])
}

package hashing

import (
	// Register the hash implementations that Preferred probes through crypto.Hash.Available.
	_ "crypto/md5"
	_ "crypto/sha256"
	_ "crypto/sha512"

	"crypto"
)

func Available(h crypto.Hash) bool { return h.Available() }

func Preferred() crypto.Hash {
	for _, h := range []crypto.Hash{crypto.SHA512, crypto.SHA256, crypto.MD5} {
		if h.Available() {
			return h
		}
	}
	return 0
}

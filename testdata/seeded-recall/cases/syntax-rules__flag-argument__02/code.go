package codec

import (
	"encoding/base64"
	"encoding/hex"
)

func Convert(data string, decode bool, useHex bool) (string, error) {
	if decode {
		if useHex {
			b, err := hex.DecodeString(data)
			return string(b), err
		}
		b, err := base64.StdEncoding.DecodeString(data)
		return string(b), err
	}
	if useHex {
		return hex.EncodeToString([]byte(data)), nil
	}
	return base64.StdEncoding.EncodeToString([]byte(data)), nil
}

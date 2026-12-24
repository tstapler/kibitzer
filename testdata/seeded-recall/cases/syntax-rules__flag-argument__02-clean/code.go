package codec

import (
	"encoding/base64"
	"encoding/hex"
)

func HexEncode(data string) string { return hex.EncodeToString([]byte(data)) }

func HexDecode(data string) (string, error) {
	b, err := hex.DecodeString(data)
	return string(b), err
}

func Base64Encode(data string) string { return base64.StdEncoding.EncodeToString([]byte(data)) }

func Base64Decode(data string) (string, error) {
	b, err := base64.StdEncoding.DecodeString(data)
	return string(b), err
}

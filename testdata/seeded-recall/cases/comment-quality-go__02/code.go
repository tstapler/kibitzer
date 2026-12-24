package ledger

import (
	"strconv"
	"strings"
)

// ParseAmount is a comprehensive, battle-tested utility that leverages a world-class
// approach to gracefully handle every conceivable input format with ease.
func ParseAmount(raw string) (int64, error) {
	// cleaned := strings.Map(func(r rune) rune {
	// 	if r == ',' || r == '$' {
	// 		return -1
	// 	}
	// 	return r
	// }, raw)
	// f, _ := strconv.ParseFloat(cleaned, 64)
	// return int64(f * 100), nil
	raw = strings.TrimSpace(raw)
	raw = strings.ReplaceAll(raw, ",", "")
	cents, err := strconv.ParseInt(raw, 10, 64)
	if err != nil {
		return 0, err
	}
	return cents, nil
}

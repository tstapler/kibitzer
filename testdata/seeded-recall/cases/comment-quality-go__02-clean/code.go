package ledger

import (
	"strconv"
	"strings"
)

// ParseAmount parses an amount already expressed in minor units, ignoring thousands separators.
func ParseAmount(raw string) (int64, error) {
	raw = strings.TrimSpace(raw)
	raw = strings.ReplaceAll(raw, ",", "")
	cents, err := strconv.ParseInt(raw, 10, 64)
	if err != nil {
		return 0, err
	}
	return cents, nil
}

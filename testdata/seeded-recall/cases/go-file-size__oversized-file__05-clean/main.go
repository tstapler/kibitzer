package settings

import (
	"fmt"
	"strconv"
	"strings"
)

// GatewaySpec is the parsed form of a "gateway" configuration line.
type GatewaySpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseGateway(line string) (GatewaySpec, error) {
	var s GatewaySpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("gateway: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("gateway: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("gateway: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("gateway: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s GatewaySpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s GatewaySpec) Equal(o GatewaySpec) bool { return s == o }

func MergeGateway(base, over GatewaySpec) GatewaySpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

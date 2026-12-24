package confparse

import (
	"fmt"
	"strconv"
	"strings"
)

// EmployeeSpec is the parsed form of a "employee" configuration line.
type EmployeeSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseEmployee(line string) (EmployeeSpec, error) {
	var s EmployeeSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("employee: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("employee: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("employee: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("employee: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s EmployeeSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s EmployeeSpec) Equal(o EmployeeSpec) bool { return s == o }

func MergeEmployee(base, over EmployeeSpec) EmployeeSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

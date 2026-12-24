package confparse

import (
	"fmt"
	"strconv"
	"strings"
)

type Value struct {
	Str  string
	Int  int
	Bool bool
	Kind string
}

func LoadConfig(src string) (map[string]map[string]Value, []string, error) {
	out := map[string]map[string]Value{}
	var warnings []string
	section := "global"
	out[section] = map[string]Value{}
	lines := strings.Split(src, "\n")
	for i := 0; i < len(lines); i++ {
		raw := lines[i]
		line := strings.TrimSpace(raw)
		if idx := strings.Index(line, "#"); idx >= 0 {
			line = strings.TrimSpace(line[:idx])
		}
		if line == "" {
			continue
		}
		if strings.HasPrefix(line, "[") {
			if !strings.HasSuffix(line, "]") {
				return nil, nil, fmt.Errorf("line %d: unterminated section", i+1)
			}
			name := strings.TrimSpace(line[1 : len(line)-1])
			if name == "" {
				return nil, nil, fmt.Errorf("line %d: empty section name", i+1)
			}
			section = name
			if _, ok := out[section]; !ok {
				out[section] = map[string]Value{}
			} else {
				warnings = append(warnings, fmt.Sprintf("line %d: section %s reopened", i+1, section))
			}
			continue
		}
		eq := strings.Index(line, "=")
		if eq < 0 {
			return nil, nil, fmt.Errorf("line %d: expected key=value", i+1)
		}
		key := strings.TrimSpace(line[:eq])
		val := strings.TrimSpace(line[eq+1:])
		if key == "" {
			return nil, nil, fmt.Errorf("line %d: empty key", i+1)
		}
		for strings.HasSuffix(val, "\\") && i+1 < len(lines) {
			val = strings.TrimSuffix(val, "\\") + strings.TrimSpace(lines[i+1])
			i++
		}
		var v Value
		switch {
		case strings.HasPrefix(val, "\"") && strings.HasSuffix(val, "\"") && len(val) >= 2:
			v = Value{Str: val[1 : len(val)-1], Kind: "string"}
		case val == "true" || val == "yes" || val == "on":
			v = Value{Bool: true, Kind: "bool"}
		case val == "false" || val == "no" || val == "off":
			v = Value{Bool: false, Kind: "bool"}
		default:
			if n, err := strconv.Atoi(val); err == nil {
				v = Value{Int: n, Kind: "int"}
			} else if strings.HasSuffix(val, "k") {
				n, err := strconv.Atoi(strings.TrimSuffix(val, "k"))
				if err != nil {
					return nil, nil, fmt.Errorf("line %d: bad number %q", i+1, val)
				}
				v = Value{Int: n * 1000, Kind: "int"}
			} else {
				v = Value{Str: val, Kind: "string"}
				warnings = append(warnings, fmt.Sprintf("line %d: unquoted string %q", i+1, val))
			}
		}
		if _, dup := out[section][key]; dup {
			warnings = append(warnings, fmt.Sprintf("line %d: %s.%s overridden", i+1, section, key))
		}
		out[section][key] = v
	}
	for name, sec := range out {
		if name == "global" {
			continue
		}
		if t, ok := sec["timeout"]; ok && t.Kind == "int" && t.Int > 3600 {
			warnings = append(warnings, fmt.Sprintf("%s.timeout exceeds one hour", name))
		}
		if p, ok := sec["port"]; ok {
			if p.Kind != "int" {
				return nil, nil, fmt.Errorf("%s.port must be an integer", name)
			}
			if p.Int < 1 || p.Int > 65535 {
				return nil, nil, fmt.Errorf("%s.port out of range", name)
			}
		}
		if h, ok := sec["host"]; ok && h.Kind == "string" && strings.ContainsAny(h.Str, " \t") {
			return nil, nil, fmt.Errorf("%s.host contains whitespace", name)
		}
	}
	return out, warnings, nil
}

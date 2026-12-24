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

type parser struct {
	out      map[string]map[string]Value
	warnings []string
	section  string
}

func LoadConfig(src string) (map[string]map[string]Value, []string, error) {
	p := &parser{out: map[string]map[string]Value{"global": {}}, section: "global"}
	lines := strings.Split(src, "\n")
	for i := 0; i < len(lines); i++ {
		line := stripComment(lines[i])
		if line == "" {
			continue
		}
		var err error
		if strings.HasPrefix(line, "[") {
			err = p.openSection(line, i+1)
		} else {
			i, err = p.assign(line, lines, i)
		}
		if err != nil {
			return nil, nil, err
		}
	}
	if err := p.check(); err != nil {
		return nil, nil, err
	}
	return p.out, p.warnings, nil
}

func stripComment(s string) string {
	if idx := strings.Index(s, "#"); idx >= 0 {
		s = s[:idx]
	}
	return strings.TrimSpace(s)
}

func (p *parser) warn(n int, format string, args ...any) {
	p.warnings = append(p.warnings, fmt.Sprintf("line %d: "+format, append([]any{n}, args...)...))
}

func (p *parser) openSection(line string, n int) error {
	if !strings.HasSuffix(line, "]") {
		return fmt.Errorf("line %d: unterminated section", n)
	}
	name := strings.TrimSpace(line[1 : len(line)-1])
	if name == "" {
		return fmt.Errorf("line %d: empty section name", n)
	}
	p.section = name
	if _, ok := p.out[name]; ok {
		p.warn(n, "section %s reopened", name)
		return nil
	}
	p.out[name] = map[string]Value{}
	return nil
}

func (p *parser) assign(line string, lines []string, i int) (int, error) {
	eq := strings.Index(line, "=")
	if eq < 0 {
		return i, fmt.Errorf("line %d: expected key=value", i+1)
	}
	key, val := strings.TrimSpace(line[:eq]), strings.TrimSpace(line[eq+1:])
	if key == "" {
		return i, fmt.Errorf("line %d: empty key", i+1)
	}
	for strings.HasSuffix(val, "\\") && i+1 < len(lines) {
		val = strings.TrimSuffix(val, "\\") + strings.TrimSpace(lines[i+1])
		i++
	}
	v, err := p.typed(val, i+1)
	if err != nil {
		return i, err
	}
	if _, dup := p.out[p.section][key]; dup {
		p.warn(i+1, "%s.%s overridden", p.section, key)
	}
	p.out[p.section][key] = v
	return i, nil
}

func (p *parser) typed(val string, n int) (Value, error) {
	switch {
	case len(val) >= 2 && strings.HasPrefix(val, "\"") && strings.HasSuffix(val, "\""):
		return Value{Str: val[1 : len(val)-1], Kind: "string"}, nil
	case val == "true" || val == "yes" || val == "on":
		return Value{Bool: true, Kind: "bool"}, nil
	case val == "false" || val == "no" || val == "off":
		return Value{Kind: "bool"}, nil
	}
	if k, err := strconv.Atoi(val); err == nil {
		return Value{Int: k, Kind: "int"}, nil
	}
	if strings.HasSuffix(val, "k") {
		k, err := strconv.Atoi(strings.TrimSuffix(val, "k"))
		if err != nil {
			return Value{}, fmt.Errorf("line %d: bad number %q", n, val)
		}
		return Value{Int: k * 1000, Kind: "int"}, nil
	}
	p.warn(n, "unquoted string %q", val)
	return Value{Str: val, Kind: "string"}, nil
}

func (p *parser) check() error {
	for name, sec := range p.out {
		if name != "global" {
			if err := checkSection(name, sec); err != nil {
				return err
			}
			if t, ok := sec["timeout"]; ok && t.Kind == "int" && t.Int > 3600 {
				p.warnings = append(p.warnings, name+".timeout exceeds one hour")
			}
		}
	}
	return nil
}

func checkSection(name string, sec map[string]Value) error {
	if pt, ok := sec["port"]; ok {
		if pt.Kind != "int" {
			return fmt.Errorf("%s.port must be an integer", name)
		}
		if pt.Int < 1 || pt.Int > 65535 {
			return fmt.Errorf("%s.port out of range", name)
		}
	}
	if h, ok := sec["host"]; ok && h.Kind == "string" && strings.ContainsAny(h.Str, " \t") {
		return fmt.Errorf("%s.host contains whitespace", name)
	}
	return nil
}

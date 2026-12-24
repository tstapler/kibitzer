package cli

import (
	"bufio"
	"fmt"
	"io"
	"os"
	"strings"
)

type options struct {
	pattern    string
	files      []string
	ignoreCase bool
	count      bool
	invert     bool
}

func parseArgs(args []string) (options, error) {
	var o options
	for _, a := range args {
		switch {
		case a == "-i":
			o.ignoreCase = true
		case a == "-c":
			o.count = true
		case a == "-v":
			o.invert = true
		case strings.HasPrefix(a, "-"):
			return o, fmt.Errorf("unknown flag %s", a)
		case o.pattern == "":
			o.pattern = a
		default:
			o.files = append(o.files, a)
		}
	}
	if o.pattern == "" {
		return o, fmt.Errorf("usage: grep [-icv] pattern files...")
	}
	if o.ignoreCase {
		o.pattern = strings.ToLower(o.pattern)
	}
	return o, nil
}

func (o options) matches(text string) bool {
	if o.ignoreCase {
		text = strings.ToLower(text)
	}
	return strings.Contains(text, o.pattern) != o.invert
}

func scanFile(name string, o options, stdout io.Writer) (int, error) {
	f, err := os.Open(name)
	if err != nil {
		return 0, err
	}
	defer f.Close()
	sc := bufio.NewScanner(f)
	n := 0
	for lineNo := 1; sc.Scan(); lineNo++ {
		if !o.matches(sc.Text()) {
			continue
		}
		n++
		if !o.count {
			prefix := ""
			if len(o.files) > 1 {
				prefix = name + ":"
			}
			fmt.Fprintf(stdout, "%s%d:%s\n", prefix, lineNo, sc.Text())
		}
	}
	return n, nil
}

func RunGrep(args []string, stdout io.Writer) int {
	o, err := parseArgs(args)
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		return 2
	}
	status := 1
	for _, name := range o.files {
		n, err := scanFile(name, o, stdout)
		if err != nil {
			fmt.Fprintf(os.Stderr, "grep: %v\n", err)
			status = 2
			continue
		}
		if n > 0 && status == 1 {
			status = 0
		}
		if o.count {
			fmt.Fprintf(stdout, "%s:%d\n", name, n)
		}
	}
	return status
}

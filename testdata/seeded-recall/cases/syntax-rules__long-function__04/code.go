package cli

import (
	"bufio"
	"fmt"
	"io"
	"os"
	"strings"
)

func RunGrep(args []string, stdout io.Writer) int {
	var pattern string
	var files []string
	ignoreCase := false
	count := false
	invert := false
	for i := 0; i < len(args); i++ {
		a := args[i]
		switch {
		case a == "-i":
			ignoreCase = true
		case a == "-c":
			count = true
		case a == "-v":
			invert = true
		case strings.HasPrefix(a, "-"):
			fmt.Fprintf(os.Stderr, "unknown flag %s\n", a)
			return 2
		case pattern == "":
			pattern = a
		default:
			files = append(files, a)
		}
	}
	if pattern == "" {
		fmt.Fprintln(os.Stderr, "usage: grep [-icv] pattern files...")
		return 2
	}
	if ignoreCase {
		pattern = strings.ToLower(pattern)
	}
	status := 1
	for _, name := range files {
		f, err := os.Open(name)
		if err != nil {
			fmt.Fprintf(os.Stderr, "grep: %v\n", err)
			status = 2
			continue
		}
		sc := bufio.NewScanner(f)
		n := 0
		lineNo := 0
		for sc.Scan() {
			lineNo++
			text := sc.Text()
			hay := text
			if ignoreCase {
				hay = strings.ToLower(text)
			}
			hit := strings.Contains(hay, pattern)
			if hit == invert {
				continue
			}
			n++
			if status == 1 {
				status = 0
			}
			if !count {
				if len(files) > 1 {
					fmt.Fprintf(stdout, "%s:%d:%s\n", name, lineNo, text)
				} else {
					fmt.Fprintf(stdout, "%d:%s\n", lineNo, text)
				}
			}
		}
		f.Close()
		if count {
			fmt.Fprintf(stdout, "%s:%d\n", name, n)
		}
	}
	return status
}

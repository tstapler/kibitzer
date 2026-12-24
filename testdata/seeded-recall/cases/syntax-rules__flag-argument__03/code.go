package cleanup

import (
	"fmt"
	"os"
)

func Purge(paths []string, dryRun bool) ([]string, error) {
	var done []string
	for _, p := range paths {
		if dryRun {
			fmt.Printf("would remove %s\n", p)
			done = append(done, p)
			continue
		}
		if err := os.Remove(p); err != nil {
			return done, err
		}
		done = append(done, p)
	}
	return done, nil
}

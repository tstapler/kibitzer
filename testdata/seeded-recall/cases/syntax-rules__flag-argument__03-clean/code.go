package cleanup

import (
	"fmt"
	"os"
)

func Preview(paths []string) []string {
	for _, p := range paths {
		fmt.Printf("would remove %s\n", p)
	}
	return paths
}

func Purge(paths []string) ([]string, error) {
	var done []string
	for _, p := range paths {
		if err := os.Remove(p); err != nil {
			return done, err
		}
		done = append(done, p)
	}
	return done, nil
}

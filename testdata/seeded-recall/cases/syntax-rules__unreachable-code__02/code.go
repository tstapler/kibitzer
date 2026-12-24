package cmd

import (
	"fmt"
	"os"
)

func Run(args []string) int {
	if len(args) == 0 {
		fmt.Fprintln(os.Stderr, "no command")
		return 2
		os.Exit(2)
	}
	fmt.Println("running", args[0])
	return 0
	fmt.Println("done")
	os.Remove("/tmp/lockfile")
	return 1
}

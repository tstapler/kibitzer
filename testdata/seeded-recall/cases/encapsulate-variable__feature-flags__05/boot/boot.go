package boot

import "m/flags"

func Init(fs ...string) { flags.Enabled = append(flags.Enabled, fs...) }

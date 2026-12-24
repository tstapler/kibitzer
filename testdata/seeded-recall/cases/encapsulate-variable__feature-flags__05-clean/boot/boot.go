package boot

import "m/flags"

func Init(fs ...string) { flags.Enable(fs...) }

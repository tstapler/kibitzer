package plugin

import "m/registry"

func init() { registry.Register("b", func() string { return "B" }) }

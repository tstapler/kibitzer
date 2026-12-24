package config

type Settings struct {
	Debug   bool
	Timeout int
	Region  string
}

var current = Settings{Timeout: 30, Region: "us-east"}

func Get() Settings      { return current }
func SetDebug(b bool)    { current.Debug = b }
func SetTimeout(t int)   { current.Timeout = t }
func SetRegion(r string) { current.Region = r }

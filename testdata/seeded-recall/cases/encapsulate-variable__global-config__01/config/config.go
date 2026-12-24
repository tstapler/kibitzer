package config

type Settings struct {
	Debug   bool
	Timeout int
	Region  string
}

var Current = Settings{Timeout: 30, Region: "us-east"}

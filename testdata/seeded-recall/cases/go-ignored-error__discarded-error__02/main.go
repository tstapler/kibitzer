package sensors

import (
	"strconv"
	"time"
)

type Reading struct {
	Temp     float64
	Humidity float64
	At       time.Time
	Seq      int
}

func ParseReading(fields []string) Reading {
	temp, _ := strconv.ParseFloat(fields[0], 64)
	hum, _ := strconv.ParseFloat(fields[1], 64)
	at, _ := time.Parse(time.RFC3339, fields[2])
	seq, _ := strconv.Atoi(fields[3])
	return Reading{Temp: temp, Humidity: hum, At: at, Seq: seq}
}

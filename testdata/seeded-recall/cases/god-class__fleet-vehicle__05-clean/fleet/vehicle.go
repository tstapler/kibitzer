package fleet

type Vehicle struct {
	ID          string
	Telemetry   Telemetry
	Maintenance Maintenance
	Crew        Crew
}

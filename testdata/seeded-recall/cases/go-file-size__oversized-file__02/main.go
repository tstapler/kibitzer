package confparse

import (
	"fmt"
	"strconv"
	"strings"
)

// EmployeeSpec is the parsed form of a "employee" configuration line.
type EmployeeSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseEmployee(line string) (EmployeeSpec, error) {
	var s EmployeeSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("employee: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("employee: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("employee: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("employee: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s EmployeeSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s EmployeeSpec) Equal(o EmployeeSpec) bool { return s == o }

func MergeEmployee(base, over EmployeeSpec) EmployeeSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// ContractSpec is the parsed form of a "contract" configuration line.
type ContractSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseContract(line string) (ContractSpec, error) {
	var s ContractSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("contract: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("contract: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("contract: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("contract: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s ContractSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s ContractSpec) Equal(o ContractSpec) bool { return s == o }

func MergeContract(base, over ContractSpec) ContractSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// VendorSpec is the parsed form of a "vendor" configuration line.
type VendorSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseVendor(line string) (VendorSpec, error) {
	var s VendorSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("vendor: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("vendor: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("vendor: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("vendor: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s VendorSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s VendorSpec) Equal(o VendorSpec) bool { return s == o }

func MergeVendor(base, over VendorSpec) VendorSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// ProjectSpec is the parsed form of a "project" configuration line.
type ProjectSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseProject(line string) (ProjectSpec, error) {
	var s ProjectSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("project: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("project: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("project: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("project: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s ProjectSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s ProjectSpec) Equal(o ProjectSpec) bool { return s == o }

func MergeProject(base, over ProjectSpec) ProjectSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// MilestoneSpec is the parsed form of a "milestone" configuration line.
type MilestoneSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseMilestone(line string) (MilestoneSpec, error) {
	var s MilestoneSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("milestone: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("milestone: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("milestone: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("milestone: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s MilestoneSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s MilestoneSpec) Equal(o MilestoneSpec) bool { return s == o }

func MergeMilestone(base, over MilestoneSpec) MilestoneSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// BudgetSpec is the parsed form of a "budget" configuration line.
type BudgetSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseBudget(line string) (BudgetSpec, error) {
	var s BudgetSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("budget: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("budget: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("budget: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("budget: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s BudgetSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s BudgetSpec) Equal(o BudgetSpec) bool { return s == o }

func MergeBudget(base, over BudgetSpec) BudgetSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// AssetSpec is the parsed form of a "asset" configuration line.
type AssetSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseAsset(line string) (AssetSpec, error) {
	var s AssetSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("asset: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("asset: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("asset: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("asset: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s AssetSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s AssetSpec) Equal(o AssetSpec) bool { return s == o }

func MergeAsset(base, over AssetSpec) AssetSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// LicenseSpec is the parsed form of a "license" configuration line.
type LicenseSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseLicense(line string) (LicenseSpec, error) {
	var s LicenseSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("license: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("license: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("license: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("license: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s LicenseSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s LicenseSpec) Equal(o LicenseSpec) bool { return s == o }

func MergeLicense(base, over LicenseSpec) LicenseSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// DeviceSpec is the parsed form of a "device" configuration line.
type DeviceSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseDevice(line string) (DeviceSpec, error) {
	var s DeviceSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("device: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("device: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("device: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("device: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s DeviceSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s DeviceSpec) Equal(o DeviceSpec) bool { return s == o }

func MergeDevice(base, over DeviceSpec) DeviceSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// SensorSpec is the parsed form of a "sensor" configuration line.
type SensorSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseSensor(line string) (SensorSpec, error) {
	var s SensorSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("sensor: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("sensor: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("sensor: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("sensor: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s SensorSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s SensorSpec) Equal(o SensorSpec) bool { return s == o }

func MergeSensor(base, over SensorSpec) SensorSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// GatewaySpec is the parsed form of a "gateway" configuration line.
type GatewaySpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseGateway(line string) (GatewaySpec, error) {
	var s GatewaySpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("gateway: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("gateway: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("gateway: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("gateway: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s GatewaySpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s GatewaySpec) Equal(o GatewaySpec) bool { return s == o }

func MergeGateway(base, over GatewaySpec) GatewaySpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// FirmwareSpec is the parsed form of a "firmware" configuration line.
type FirmwareSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseFirmware(line string) (FirmwareSpec, error) {
	var s FirmwareSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("firmware: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("firmware: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("firmware: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("firmware: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s FirmwareSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s FirmwareSpec) Equal(o FirmwareSpec) bool { return s == o }

func MergeFirmware(base, over FirmwareSpec) FirmwareSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// SessionSpec is the parsed form of a "session" configuration line.
type SessionSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseSession(line string) (SessionSpec, error) {
	var s SessionSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("session: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("session: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("session: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("session: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s SessionSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s SessionSpec) Equal(o SessionSpec) bool { return s == o }

func MergeSession(base, over SessionSpec) SessionSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// Device2Spec is the parsed form of a "device2" configuration line.
type Device2Spec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseDevice2(line string) (Device2Spec, error) {
	var s Device2Spec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("device2: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("device2: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("device2: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("device2: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s Device2Spec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s Device2Spec) Equal(o Device2Spec) bool { return s == o }

func MergeDevice2(base, over Device2Spec) Device2Spec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// BookingSpec is the parsed form of a "booking" configuration line.
type BookingSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseBooking(line string) (BookingSpec, error) {
	var s BookingSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("booking: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("booking: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("booking: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("booking: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s BookingSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s BookingSpec) Equal(o BookingSpec) bool { return s == o }

func MergeBooking(base, over BookingSpec) BookingSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// RoomSpec is the parsed form of a "room" configuration line.
type RoomSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseRoom(line string) (RoomSpec, error) {
	var s RoomSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("room: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("room: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("room: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("room: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s RoomSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s RoomSpec) Equal(o RoomSpec) bool { return s == o }

func MergeRoom(base, over RoomSpec) RoomSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// GuestSpec is the parsed form of a "guest" configuration line.
type GuestSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseGuest(line string) (GuestSpec, error) {
	var s GuestSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("guest: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("guest: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("guest: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("guest: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s GuestSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s GuestSpec) Equal(o GuestSpec) bool { return s == o }

func MergeGuest(base, over GuestSpec) GuestSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// MenuSpec is the parsed form of a "menu" configuration line.
type MenuSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseMenu(line string) (MenuSpec, error) {
	var s MenuSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("menu: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("menu: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("menu: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("menu: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s MenuSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s MenuSpec) Equal(o MenuSpec) bool { return s == o }

func MergeMenu(base, over MenuSpec) MenuSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// RecipeSpec is the parsed form of a "recipe" configuration line.
type RecipeSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseRecipe(line string) (RecipeSpec, error) {
	var s RecipeSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("recipe: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("recipe: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("recipe: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("recipe: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s RecipeSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s RecipeSpec) Equal(o RecipeSpec) bool { return s == o }

func MergeRecipe(base, over RecipeSpec) RecipeSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// IngredientSpec is the parsed form of a "ingredient" configuration line.
type IngredientSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseIngredient(line string) (IngredientSpec, error) {
	var s IngredientSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("ingredient: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("ingredient: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("ingredient: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("ingredient: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s IngredientSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s IngredientSpec) Equal(o IngredientSpec) bool { return s == o }

func MergeIngredient(base, over IngredientSpec) IngredientSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// CourseSpec is the parsed form of a "course" configuration line.
type CourseSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseCourse(line string) (CourseSpec, error) {
	var s CourseSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("course: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("course: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("course: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("course: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s CourseSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s CourseSpec) Equal(o CourseSpec) bool { return s == o }

func MergeCourse(base, over CourseSpec) CourseSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// LessonSpec is the parsed form of a "lesson" configuration line.
type LessonSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseLesson(line string) (LessonSpec, error) {
	var s LessonSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("lesson: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("lesson: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("lesson: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("lesson: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s LessonSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s LessonSpec) Equal(o LessonSpec) bool { return s == o }

func MergeLesson(base, over LessonSpec) LessonSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// StudentSpec is the parsed form of a "student" configuration line.
type StudentSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseStudent(line string) (StudentSpec, error) {
	var s StudentSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("student: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("student: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("student: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("student: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s StudentSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s StudentSpec) Equal(o StudentSpec) bool { return s == o }

func MergeStudent(base, over StudentSpec) StudentSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// GradeSpec is the parsed form of a "grade" configuration line.
type GradeSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseGrade(line string) (GradeSpec, error) {
	var s GradeSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("grade: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("grade: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("grade: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("grade: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s GradeSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s GradeSpec) Equal(o GradeSpec) bool { return s == o }

func MergeGrade(base, over GradeSpec) GradeSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// ExamSpec is the parsed form of a "exam" configuration line.
type ExamSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseExam(line string) (ExamSpec, error) {
	var s ExamSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("exam: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("exam: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("exam: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("exam: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s ExamSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s ExamSpec) Equal(o ExamSpec) bool { return s == o }

func MergeExam(base, over ExamSpec) ExamSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// PatientSpec is the parsed form of a "patient" configuration line.
type PatientSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParsePatient(line string) (PatientSpec, error) {
	var s PatientSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("patient: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("patient: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("patient: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("patient: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s PatientSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s PatientSpec) Equal(o PatientSpec) bool { return s == o }

func MergePatient(base, over PatientSpec) PatientSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// VisitSpec is the parsed form of a "visit" configuration line.
type VisitSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseVisit(line string) (VisitSpec, error) {
	var s VisitSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("visit: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("visit: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("visit: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("visit: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s VisitSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s VisitSpec) Equal(o VisitSpec) bool { return s == o }

func MergeVisit(base, over VisitSpec) VisitSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// PrescriptionSpec is the parsed form of a "prescription" configuration line.
type PrescriptionSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParsePrescription(line string) (PrescriptionSpec, error) {
	var s PrescriptionSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("prescription: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("prescription: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("prescription: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("prescription: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s PrescriptionSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s PrescriptionSpec) Equal(o PrescriptionSpec) bool { return s == o }

func MergePrescription(base, over PrescriptionSpec) PrescriptionSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// ClinicSpec is the parsed form of a "clinic" configuration line.
type ClinicSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseClinic(line string) (ClinicSpec, error) {
	var s ClinicSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("clinic: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("clinic: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("clinic: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("clinic: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s ClinicSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s ClinicSpec) Equal(o ClinicSpec) bool { return s == o }

func MergeClinic(base, over ClinicSpec) ClinicSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

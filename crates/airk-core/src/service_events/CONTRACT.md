# Native service events

`service_events.rs` owns the native observation types. The service registry
retains management events and pages them through `ControlMethod::Events`.
That content-free registry and its existing cursor stay available to the
current Admin and I2 management observers.

# Ssmile

# Goals

- [ ] Finish Semantics
- [ ] Create Interpreter

## Camera configuration

Camera blocks accept optional inline configuration. Omitted values use the
default configuration (`127.0.0.1`, port `8080`, and the current directory):

```text
camera1() {
    snapshot
}

camera2(ip = 127.0.0.0, port = 8080, savedir = ./save_clips/etc, nameformat = "{id}-{timestamp}") {
    snapshot
}
```

The supported keys are `ip`, `port`, `savedir`, and `nameformat`. The name
format supports `{id}`, `{timestamp}`, `{year}`, `{month}`, and `{day}`; numeric
date fields can be zero-padded, such as `{month:02}`. Existing named config
placeholders, such as `camera1(config1)`, continue to use the defaults.

# Ssmile

Ssmile, which stands for Ssmile is a Surveillance Management Interface Language
Evidently, is a toy language written in Rust we designed for ECS 240 at UC Davis
to control network cameras in place of NVR's. Instead of, setting up an NVR such
as [frigate](https://github.com/blakeblackshear/frigate), and configuring many
options that home users may not care about; you can write simple scripts to
control your network cameras. This is not fully in place of NVR's however, as
the scripts could be implemented within those NVR's for easy configuration of
certain camera actions.

# Getting Started
## Language Design 

The language is designed to be as simple as possible, and as such there are very
few actions implemented. Of the supported actions there are 2 types, static and
continuous. Static actions execute a single time, and are often for
configuration, but can be for single time things such as taking a photo. The
only continuous action currently is record.

+------------------+------------+-------------------------------------------+
| Action keyword   | Type       | Effect                                    |
+------------------+------------+-------------------------------------------+
|        |            | record indefinitely on the camera         |
|        |            | The reference interpreter, and compiler   |
| record | continuous | create 5 minute clips with this, however, |
|        |            | this is considered undefined and other    |
|        |            | implementations may vary                  |
+------------------+------------+-------------------------------------------+
| screenshot | static | Take a photo using the camera |
+------------------+------------+-------------------------------------------+
|                  |            | Toggle the mic on the camera, while       |
|                  |            | It is undefined what happens on the first |
| mic toggle       | static     | call, the reference interpreter and       |
|                  |            | compiler simply toggle the mic on/off     |
|                  |            | regardless of current state               |
+------------------+------------+-------------------------------------------+
|                  |            | Toggle the mic on the camera, while       |
|                  |            | It is undefined what happens on the first |
| timestamp toggle | static     | call, the reference interpreter and       |
|                  |            | compiler simply toggle the mic on/off     |
|                  |            | regardless of current state               |
+------------------+------------+-------------------------------------------+

Along with you can run them in loops or on schedules the relevant keywords are:

| Timing keyword            | Usage                        | Effect                                            |
|---------------------------|------------------------------|---------------------------------------------------|
| `at`                      | `<action> at <Time>`         | Runs the actions at <Time> from the program start |
| `every`                   | `<static> every <Time>`      | Runs the static action every <Time> period        |
| `every`                   | `<static> every <Time>`      | Runs the static action every <Time> period        |
| `every <Time> for <Time>` | `<static> every X for Y`     | Runs the static action every X period(s)          |
|                           |                              | until the program has run for Y period(s)         |
| `every <Time> for <Time>` | `<continuous> every X for Y` | Runs the continuous action for Y time every X     |
|                           |                              | period(s), this action may overlap with itself    |

** Note `at` can actually combine with every timing keyword to run the
actions at a specified time from program start.**

Time can be written any of the following ways, note X is always an unsigned integer. 

| Time Keyword | Usage       | Value   |
|--------------|-------------|---------|
| `s`          | `X s`       | seconds |
| `sec`        | `X sec`     | seconds |
| `secs`       | `X secs`    | seconds |
| `second`     | `X second`  | seconds |
| `seconds`    | `X seconds` | seconds |
| `m`          | `X m`       | minutes |
| `min`        | `X min`     | minutes |
| `mins`       | `X mins`    | minutes |
| `minute`     | `X minute`  | minutes |
| `minutes`    | `X minutes` | minutes |
| `h`          | `X h`       | hours   |
| `hr`         | `X hr`      | hours   |
| `hrs`        | `X hrs`     | hours   |
| `hour`       | `X hour`    | hours   |
| `hours`      | `X hours`   | hours   |

** Note : You cannot chain together times such as: `5m3s`, instead you would do:
`303s`.**

All of these commands must be wrapped in a camera configuration block.

## Camera configuration

Camera blocks accept optional inline configuration. Omitted values use the
default configuration (`127.0.0.1`, port `8080`, and the current directory):

```Ssmile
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

With this you are ready to make a [Ssmile program](#making-ssmile-programs).

## Oddities

### Overlapping Videos

Certain actions can overlap, and this is by design. If you run `record every 5s
for 10s`, and you leave it running for 20 seconds, there should be 5 video files
being shown on the computer, with 2 of them (t=15, t=20), likely, slightly corrupted as they were
stopped before they finished recording. This does mean there is overlap between
videos, and this was by choice, that way when pulling videos down, you may not
need to stitch them back together to view a single action.

### Will not currently work on any real cameras

As this was a toy language designed for a class (with little time to implement),
this will not work on any real cameras. We make network calls that do not exist
on any real camera, but do with our simulator. Most of the constructs can be
implemented, but not as simply as shown in our current implementation as we do
not actually send any data back from the camera. They also do not allow multiple
recordings happening at once.

### Saving is absolutely useless currently

Since we did not actually transfer any data, we do not save. Realistically, the
language would need to be updated with either a smb:// nfs:// or some other
extension that allows the cameras to save to a network location (if running
directly on the camera), or to capture the videos in a thread and save them
within the program itself. Currently, it does none of that, as this was a proof
of concept language, not a real implementation for cameras.

# Making Ssmile Programs

All Ssmile programs start by defining a [camera block](#camera-configuration).
The camera identifier can be anything. 

```Ssmile
camera1(config) {
}

kitchen(config) {
}

hallway(config) {
}

etc(config) {
}
```

In the config, you may either use defaults (see [camera
configuration](#camera-configuration), or specify ip, port, savedir, nameformat,
date, and time. We have no idea why you would like to do those last 2 (as it
will just pull from your system time), and as such have left them unimplemented.
In this case since there are many cameras, you **should** specify ip and port,
you do not have to, but that will lead to many identifiers for the same camera,
and get confusing for you. However, the language will not prevent you.

Inside each camera block, you put the actions you want accomplished, separated
by a newline. In the code below, camera1 will record indefinitely, and take
screenshots every 6 minutes. Kitchen will do the same, but it will record 10
minute video clips, and hallway will only take screenshots every second.

```Ssmile
camera1(ip = 192.168.0.34) {
    screenshot every 6 m
    record
}

kitchen(ip = 192.168.0.35) {
    record every 10 m for 10 m 
    screenshot every 6 minutes
}

hallway(ip = 192.168.0.36) {
    screenshot every 1 second
}
```

Save this as code.ssmile, or whatever name you would like, and start testing!!!

## Testing

Before compiling the program, it is recommended that you test it with the
interpreter. While you can run the interpreter indefinitely, running a compiled
binary tends to be easier.

Since this [does not currently work on real cameras](#will-not-currently-work-on-any-real-cameras),
you must first start the simulator. The TCP stack does work so you can run it on
a different computer if you would like to try running on a different IP than
localhost. From within the root of this repository simply run:

```
cargo run network simulator
```

The computer should compile and start the simulator on port 9000.
From here in another terminal window, in the root of this repository run:

```
cargo run interpret <path-to-your-code>
```

So long as there are no errors in your code, this runs the interpreter, and you
should see what is happening on the camera in the simulator! If you want to
compile a binary, however, then in the root of this repository run:

```
cargo run compile <path-to-your-code>
```

This will output a new file <path-to-your-code>.rs where your code is.
You can compile this with rustc, and run it as below:

```
rustc compiled_code.rs
./compiled_code
```

You should see the simulator once again spring to life and show what would
happen on real cameras!

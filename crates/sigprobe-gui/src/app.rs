use sigprobe_core::model::{BenchSnapshot, FaultProfile, ProbeConfig};
use sigprobe_core::BenchMonitor;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum WorkerCommand {
    SetMode(FaultProfile),
    UpdateConfig(ProbeConfig),
    RunActiveProbe,
    SetPaused(bool),
    ResetFlaps,
}

pub fn spawn_bench_worker() -> (Sender<WorkerCommand>, Receiver<BenchSnapshot>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
    let (snap_tx, snap_rx) = mpsc::channel::<BenchSnapshot>();

    thread::Builder::new()
        .name("sigprobe-hw-worker".into())
        .spawn(move || {
            let mut monitor = BenchMonitor::new(FaultProfile::LiveHardware);
            let mut paused = false;
            let poll_interval = Duration::from_millis(1500);

            let _ = snap_tx.send(monitor.sample(false));
            let mut last_poll = Instant::now();

            loop {
                match cmd_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(WorkerCommand::SetMode(mode)) => {
                        monitor.set_mode(mode);
                        let _ = snap_tx.send(monitor.sample(true));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::UpdateConfig(cfg)) => {
                        monitor.set_config(cfg);
                        let _ = snap_tx.send(monitor.sample(monitor.mode().is_simulated()));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::RunActiveProbe) => {
                        let _ = snap_tx.send(monitor.sample(true));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::SetPaused(p)) => {
                        paused = p;
                    }
                    Ok(WorkerCommand::ResetFlaps) => {
                        monitor.reset_flaps();
                        let _ = snap_tx.send(monitor.sample(false));
                        last_poll = Instant::now();
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if !paused && last_poll.elapsed() >= poll_interval {
                            if snap_tx.send(monitor.sample(false)).is_err() {
                                break;
                            }
                            last_poll = Instant::now();
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .expect("spawn sigprobe background worker thread");

    (cmd_tx, snap_rx)
}

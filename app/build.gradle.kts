import javax.inject.Inject

plugins {
    id("com.android.application")
}

/** Builds core/browser-jni for the processor types given by the property "abis". */
@CacheableTask
abstract class BuildCore @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:Internal abstract val core: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:Input abstract val ndkVersion: Property<String>
    @get:Input abstract val abis: ListProperty<String>
    @get:Input abstract val minSdk: Property<Int>
    @get:Input abstract val rustVersion: Property<String>
    @get:OutputDirectory abstract val output: DirectoryProperty

    @TaskAction fun build() {
        output.get().asFile.deleteRecursively()
        val bin = ndk.get().asFile.resolve("toolchains/llvm/prebuilt").listFiles()!!.single().resolve("bin")
        for (abi in abis.get()) {
            val target = TARGETS.getValue(abi)
            val clang = target.replace("armv7-", "armv7a-") + minSdk.get() + "-clang"
            exec.exec {
                workingDir(core)
                commandLine("cargo", "build", "--locked", "--release", "--package", "browser-jni", "--target", target)
                environment("CARGO_TARGET_${target.uppercase().replace('-', '_')}_LINKER", bin.resolve(clang).path)
                // Paths of the machine it was built on have no place in the app.
                environment("CARGO_TARGET_${target.uppercase().replace('-', '_')}_RUSTFLAGS", REMAP.joinToString(" ") { "--remap-path-prefix=${it.first()}=${it.last()}" })
            }
            core.get().file("target/$target/release/libbrowser_jni.so").asFile
                .copyTo(output.get().file("$abi/libbrowser_jni.so").asFile)
        }
    }

    private companion object {
        val TARGETS = mapOf(
            "arm64-v8a" to "aarch64-linux-android",
            "armeabi-v7a" to "armv7-linux-androideabi",
            "x86_64" to "x86_64-linux-android",
        )
        val REMAP = listOf(listOf(System.getenv("CARGO_HOME") ?: (System.getProperty("user.home") + "/.cargo"), "cargo"))
    }
}

android {
    // WebView sends the application ID to every site (X-Requested-With), so it must not identify
    // anyone.
    namespace = "minimal.browser"
    compileSdk = 37
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "minimal.browser"
        minSdk = 33
        targetSdk = 37
        versionCode = 1
        versionName = "0.1"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    // No dependency metadata encrypted for Google in the APK.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    buildFeatures.buildConfig = true

    testOptions.unitTests.isIncludeAndroidResources = true

    lint {
        warningsAsErrors = false
        abortOnError = true
    }
}

val buildCore = tasks.register<BuildCore>("buildCore") {
    core = rootProject.layout.projectDirectory.dir("core")
    sources.from(rootProject.fileTree("core") { exclude("target", "testdata", "**/tests", "**/examples") })
    ndk = androidComponents.sdkComponents.ndkDirectory
    ndkVersion = android.ndkVersion
    minSdk = 33
    abis = providers.gradleProperty("abis").orElse("arm64-v8a,armeabi-v7a,x86_64").map { it.split(',') }
    rustVersion = providers.exec {
        workingDir(rootProject.file("core"))
        commandLine("rustc", "--version")
    }.standardOutput.asText
}

androidComponents.onVariants { variant ->
    variant.sources.jniLibs?.addGeneratedSourceDirectory(buildCore, BuildCore::output)
}

// Unit tests use the core as well, built for the machine they run on.
val buildHostCore = tasks.register<Exec>("buildHostCore") {
    workingDir(rootProject.file("core"))
    commandLine("cargo", "build", "--locked", "--release", "--package", "browser-jni")
}

tasks.withType<Test>().configureEach {
    dependsOn(buildHostCore)
    // Robolectric loads classes several times, but Java loads a library only once.
    setForkEvery(1)
    systemProperty("java.library.path", rootProject.file("core/target/release").path)
    systemProperty("screens", layout.buildDirectory.dir("screens").get().asFile.path)
    // Address of a server for tests of synchronisation, see SyncTest.
    systemProperty("webdav", providers.gradleProperty("webdav").getOrElse(""))
    // Robolectric reaches into the JDK.
    jvmArgs("--add-opens=java.base/java.lang=ALL-UNNAMED", "--add-opens=java.base/java.util=ALL-UNNAMED", "--add-opens=java.base/java.io=ALL-UNNAMED")
}

dependencies {
    implementation("androidx.webkit:webkit:1.18.0")
    // Android's own client does not know the methods of WebDAV.
    implementation("com.squareup.okhttp3:okhttp:5.5.1")
    testImplementation("junit:junit:4.13.2")
    // Shows screens without a device.
    testImplementation("org.robolectric:robolectric:4.18.1")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
}
